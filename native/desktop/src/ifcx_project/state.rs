//! The project as it is at one moment, in memory: what a change did can be
//! taken back with it, whatever the change was. What is large in it is
//! shared with the window and not copied.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use iced::Task;

use super::document::Document;
use super::file::Beside;
use super::Open;
use crate::{camera_views, Message, Studio};

struct Moment {
    document: Document,
    beside: Beside,
    /// The file of the project, for a moment that takes that along.
    open: Option<Open>,
    active: Option<PathBuf>,
}

#[derive(Clone)]
pub struct ProjectState(Arc<Moment>);

impl std::fmt::Debug for ProjectState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ProjectState({} scans)", self.0.document.scans.len())
    }
}

/// Whether two documents hold the same work. A scan that is in no file yet
/// gets another node every time it is asked for, and how the window is
/// arranged is no work.
pub(super) fn same_work(one: &Document, other: &Document) -> bool {
    if one.scans.len() != other.scans.len() {
        return false;
    }
    let mut other = other.clone();
    other.workspace.clone_from(&one.workspace);
    for (scan, known) in other.scans.iter_mut().zip(&one.scans) {
        scan.id.clone_from(&known.id);
        scan.slot = known.slot;
        scan.relative.clone_from(&known.relative);
        scan.sha256.clone_from(&known.sha256);
        if let (Some(file), Some(known)) = (&mut scan.deletions, &known.deletions) {
            file.file.clone_from(&known.file);
        }
        if let (Some(file), Some(known)) = (&mut scan.mesh, &known.mesh) {
            file.file.clone_from(&known.file);
        }
        if let (Some(file), Some(known)) = (&mut scan.colours, &known.colours) {
            file.file.clone_from(&known.file);
        }
        if let (Some(file), Some(known)) = (&mut scan.texture, &known.texture) {
            file.file.clone_from(&known.file);
        }
        if let (Some(file), Some(known)) = (&mut scan.faces, &known.faces) {
            // The file of the faces names the scans, so its sum follows them.
            file.file.clone_from(&known.file);
            file.sha256.clone_from(&known.sha256);
        }
    }
    *one == other
}

impl ProjectState {
    pub fn same(&self, other: &Self) -> bool {
        same_work(&self.0.document, &other.0.document)
    }
}

impl Studio {
    /// The project as it is now, `with_file` also with the file it is in.
    pub(crate) fn project_state(&self, with_file: bool) -> Result<ProjectState, String> {
        let (document, _) = self.project_document()?;
        let beside = self.project_beside(&document);
        let open = self.project.open.clone().filter(|_| with_file);
        let active = self
            .active
            .and_then(|index| self.clouds.get(index))
            .map(|entry| entry.cloud.path.clone());
        Ok(ProjectState(Arc::new(Moment {
            active,
            document,
            beside,
            open,
        })))
    }

    /// Whether something was changed that is in no file.
    pub(crate) fn project_unsaved(&self) -> bool {
        match (&self.project.open, self.project_document()) {
            (Some(open), Ok((document, _))) => !same_work(&open.document, &document),
            (None, Ok((document, _))) => !document.scans.is_empty(),
            // It cannot be said, such as while a scan is still being read.
            (_, Err(_)) => !self.clouds.is_empty(),
        }
    }

    /// Put the project back as it was at a moment. The file it was opened
    /// from and what that holds stay as they are, unless the moment has them.
    pub(crate) fn restore_project_state(&mut self, state: &ProjectState) -> Task<Message> {
        let Moment {
            document,
            beside,
            open,
            active,
        } = &*state.0;
        let now = self
            .project_document()
            .map(|(document, _)| document)
            .unwrap_or_default();
        let sources: HashSet<_> = document
            .scans
            .iter()
            .map(|scan| camera_views::source_key(&scan.path))
            .collect();
        let known = |guid: &str| {
            now.views.iter().any(|view| view.guid == guid)
                || now.drawings.iter().any(|drawing| drawing.guid == guid)
                || now.sheets.iter().any(|sheet| sheet.guid == guid)
        };
        let mut views = self.views.list.clone();
        views.retain(|view| !known(&view.guid));
        views.extend(document.views.iter().cloned());
        let mut drawings = self.drawing_view.saved.clone();
        drawings.retain(|drawing| !known(&drawing.guid));
        drawings.extend(document.drawings.iter().cloned());
        let mut sheets = self.layouts.list.clone();
        sheets.retain(|sheet| !known(&sheet.guid));
        sheets.extend(document.sheets.iter().cloned());
        for stored in [
            camera_views::save(&views),
            crate::saved_drawings::save(&drawings),
            crate::layouts::model::save(&sheets),
        ] {
            if let Err(error) = stored {
                self.status = format!("the views could not be stored: {error}");
            }
        }
        self.views.list = views;
        self.drawing_view.replace_saved(drawings);
        self.layouts.list = sheets;
        self.layouts.annotations_changed();

        let others = (0..self.clouds.len())
            .filter(|index| {
                !sources.contains(&camera_views::source_key(&self.clouds[*index].cloud.path))
            })
            .collect();
        let mut tasks = vec![self.remove_clouds(others)];
        for entry in &mut self.clouds {
            entry.colours = None;
            entry.faces = None;
            entry.texture = None;
            entry.texture_visible = false;
            if !entry.mesh_from_file && !entry.cloud.points.is_empty() {
                entry.mesh = None;
                entry.mesh_topology = None;
            }
        }
        self.project.masks.clone_from(&beside.masks);
        self.project.meshes = beside
            .meshes
            .iter()
            .map(|(id, mesh)| {
                let topology = pointcloud_core::mesh_topology(mesh);
                (id.clone(), (Arc::clone(mesh), topology))
            })
            .collect();
        self.project.colours.clone_from(&beside.colours);
        self.project.faces.clone_from(&beside.faces);
        self.project.textures.clone_from(&beside.textures);
        let here: Vec<_> = self
            .open_scan_paths()
            .iter()
            .map(|path| camera_views::source_key(path))
            .collect();
        let missing: Vec<_> = document
            .scans
            .iter()
            .filter(|scan| !here.contains(&camera_views::source_key(&scan.path)))
            .map(|scan| scan.path.clone())
            .collect();
        if open.is_some() {
            self.project.open.clone_from(open);
        }
        self.project.waiting.clone_from(&document.scans);
        self.project.taking_back = Some(document.clone());
        self.project.active_then.clone_from(active);
        if document.scans.is_empty() {
            self.project.taking_back = None;
            self.restore_project_section(document.section);
            self.class_visibility = document.classes;
            self.measure.current.clone_from(&document.measurement);
        }
        for path in missing {
            tasks.push(self.load(path));
        }
        tasks.push(self.settle_project());
        self.revision += 1;
        Task::batch(tasks)
    }
}
