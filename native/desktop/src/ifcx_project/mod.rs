//! A project as an IFCX file: which scans are open and where they stand,
//! with their saved views, drawings and sheets. The points stay in the scan
//! files, which the project names with a path from its own folder and a
//! checksum. What other software keeps in the same file stays as it is.

pub(crate) mod document;
mod faces_file;
pub(crate) mod file;
mod mesh_file;
mod state;
#[cfg(test)]
mod tests;
pub(crate) use state::ProjectState;
mod texture_file;
mod workspace;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use iced::Task;
use serde_json::{json, Value};

use crate::mesh_texture_preview::BakedTexture;
pub use document::SCHEMA_VERSION;
use document::{ColourFile, Deletions, Document, FaceFile, MeshFile, Scan, TextureFile};
use file::{Checksums, Colours, Loaded, Masks, Meshes, ReadMeshes, Saved};
use pointcloud_core::photo_colour::PointColours;
use pointcloud_core::surfaces::DetectedSurfaces;
use pointcloud_core::MeshGeometry;

use crate::camera_views::{self, SavedView, SectionBox};
use crate::i18n::{key, tr, tr_args};
use crate::layouts::Layout;
use crate::saved_drawings::{self, SavedDrawing};
use crate::view_tabs::TabId;
use crate::{display_name, Message, Studio};

/// The extension of a project.
pub const EXTENSION: &str = "ifcx";
/// How many names a message gives before it counts the rest.
const NAMED: usize = 3;

#[derive(Debug, Clone)]
pub enum ProjectAction {
    Save,
    SaveAs,
    /// The file chosen to save in, or none.
    Chosen(Option<PathBuf>),
    /// A project was read, for the job of the local API that asked for it.
    Opened(Result<Box<Loaded>, String>, Option<String>),
    Saved(Result<Box<Saved>, String>, Vec<String>, Option<String>),
}

/// The project that is open.
#[derive(Debug, Clone)]
pub struct Open {
    pub path: PathBuf,
    /// The release of the shared schema its file names.
    pub schema: Option<String>,
    /// The identifier of the file.
    id: String,
    /// The text of the file as it was opened, with what was saved since.
    text: String,
    /// What this application writes for that.
    base: Value,
    document: Document,
    /// The section box as the window took it over: it is kept there as parts
    /// of the model, so that it reads back a little different.
    section: Option<SectionBox>,
}

#[derive(Debug, Default)]
pub struct ProjectTool {
    pub open: Option<Open>,
    /// Scans of the project that are not loaded yet.
    waiting: Vec<Scan>,
    /// Whether a project is being read or written.
    pending: bool,
    checksums: Checksums,
    /// The deleted points of the project that was opened, until its scans
    /// are loaded.
    masks: Masks,
    /// The meshes of the project that was opened, until its scans are
    /// loaded.
    meshes: ReadMeshes,
    /// The checksums of the meshes of the window, worked out once for each.
    mesh_sums: std::cell::RefCell<Vec<(Arc<MeshGeometry>, String)>>,
    /// The photo colours of the project that was opened, until its scans
    /// are loaded.
    colours: Colours,
    /// The checksums of the photo colours of the window, worked out once
    /// for each.
    colour_sums: std::cell::RefCell<Vec<(Arc<PointColours>, String)>>,
    /// The faces of the project that was opened, until its scans are loaded.
    faces: file::Faces,
    /// The checksums of the files of faces of the window, worked out once
    /// for each: the faces, what else their file says, and the checksum.
    face_sums: std::cell::RefCell<Vec<(Arc<DetectedSurfaces>, String, String)>>,
    /// The textures of the project that was opened, until its scans are
    /// loaded.
    textures: file::Textures,
    /// The project as it was at a moment that is being put back, while its
    /// scans are read; it goes before what the file says.
    taking_back: Option<Document>,
    /// A project was read and is still to be put in the window, which waits
    /// for its scans when it has any.
    opening: bool,
    /// The scan that was the active one at that moment.
    active_then: Option<PathBuf>,
    /// The workspace was left while its project was being saved.
    left: bool,
    /// There is no window: a script may save a project it has yet to fill.
    pub(crate) alone: bool,
    /// The layout of the window as it was when that of the project was put
    /// back or saved: while it is the same, the project keeps what it has.
    layout_shown: Option<Option<workspace::WorkspaceData>>,
    /// The checksums of the textures of the window, worked out once for each.
    texture_sums: std::cell::RefCell<Vec<(Arc<BakedTexture>, String)>>,
}

impl ProjectTool {
    pub fn busy(&self) -> bool {
        self.pending
    }

    /// What `status.result.project` reports.
    pub fn value(&self) -> Value {
        self.open.as_ref().map_or(Value::Null, |open| {
            json!({
                "path": open.path,
                "schema": open.schema,
                "scans": open.document.scans.len(),
                "views": open.document.views.len(),
                "drawings": open.document.drawings.len(),
                "sheets": open.document.sheets.len(),
                "waiting": self.waiting.iter().map(|scan| &scan.relative).collect::<Vec<_>>(),
            })
        })
    }
}

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

/// The first names of a list and how many more there are.
fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.into_iter().collect();
    let mut text = names[..names.len().min(NAMED)].join(", ");
    if names.len() > NAMED {
        text.push_str(&format!(" and {} more", names.len() - NAMED));
    }
    text
}

fn known_where() -> Option<PathBuf> {
    camera_views::directory().map(|directory| directory.join("project-items.json"))
}

/// What each project held of views, drawings and sheets when this computer
/// last read or wrote it, by the identifiers of the file and the item.
type Known = BTreeMap<String, BTreeMap<String, String>>;

fn read_known() -> Known {
    known_where()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn remember(id: &str, document: &Document) {
    let mut known = read_known();
    known.insert(id.to_owned(), document.prints());
    if let Some(path) = known_where() {
        // Without it, an item that changed here and in the file is kept twice.
        let _ = camera_views::write_json(&path, &known);
    }
}

/// The items of this computer with those of a file. An item of the file goes
/// before the one here; one that was changed here since the project was last
/// read or written is kept as a copy. One the project held, and that the file
/// no longer has, was deleted by someone else.
fn merged<T: Clone + PartialEq>(
    local: &[T],
    file: &[T],
    known: &BTreeMap<String, String>,
    guid: impl Fn(&T) -> &str,
    print: impl Fn(&T) -> String,
    copy: impl Fn(&T, &[T]) -> T,
) -> Vec<T> {
    let mut all: Vec<T> = Vec::new();
    let mut changed = Vec::new();
    for item in local {
        let same = known.get(guid(item)).is_some_and(|was| *was == print(item));
        match file.iter().find(|other| guid(other) == guid(item)) {
            Some(other) => {
                all.push(other.clone());
                if !same && print(other) != print(item) {
                    changed.push(item);
                }
            }
            None if same => {}
            None => all.push(item.clone()),
        }
    }
    for item in file {
        if !all.iter().any(|other| guid(other) == guid(item)) {
            all.push(item.clone());
        }
    }
    for item in changed {
        let item = copy(item, &all);
        all.push(item);
    }
    all
}

/// The mesh that was made of the points of a scan, not the one in its file.
fn generated_mesh(entry: &crate::CloudEntry) -> Option<&Arc<MeshGeometry>> {
    entry
        .mesh
        .as_ref()
        .filter(|_| !entry.cloud.points.is_empty() && !entry.mesh_from_file)
}

/// The colours the points of a scan were given from photos.
fn photo_colours(entry: &crate::CloudEntry) -> Option<&Arc<PointColours>> {
    entry.colours.as_ref().filter(|colours| !colours.is_empty())
}

/// The photo texture of the mesh that was made of the points of a scan.
fn mesh_texture(entry: &crate::CloudEntry) -> Option<&Arc<BakedTexture>> {
    let mesh = generated_mesh(entry)?;
    entry
        .texture
        .as_ref()
        .filter(|texture| Arc::ptr_eq(&texture.mesh, mesh))
}

impl Studio {
    pub(crate) fn update_project(&mut self, action: ProjectAction) -> Task<Message> {
        match action {
            ProjectAction::Save => match self.project.open.as_ref().map(|open| open.path.clone()) {
                Some(path) => self.save_project(path, None, false),
                None => self.update_project(ProjectAction::SaveAs),
            },
            ProjectAction::SaveAs => {
                // Say what stands in the way before asking for a file.
                if let Err(error) = self.project_document() {
                    self.status = error;
                    return Task::none();
                }
                let folder = match &self.project.open {
                    Some(open) => open.path.parent(),
                    None => self.clouds[0].cloud.path.parent(),
                }
                .map(Path::to_path_buf);
                let title = tr("Save project as");
                Task::perform(
                    async move {
                        let mut dialog = crate::managed::file_dialog()
                            .set_title(title)
                            .add_filter("IFCX", &[EXTENSION])
                            .set_file_name("project.ifcx");
                        if let Some(folder) = folder {
                            dialog = dialog.set_directory(folder);
                        }
                        dialog
                            .save_file()
                            .await
                            .map(|file| file.path().to_path_buf())
                    },
                    |path| Message::Project(ProjectAction::Chosen(path)),
                )
            }
            ProjectAction::Chosen(None) => Task::none(),
            ProjectAction::Chosen(Some(mut path)) => {
                if !is_project(&path) {
                    let mut name = path.into_os_string();
                    name.push(".ifcx");
                    path = name.into();
                }
                self.save_project(path, None, false)
            }
            ProjectAction::Opened(result, job) => {
                self.project.pending = false;
                let result = result.and_then(|loaded| self.adopt_project(*loaded));
                let (answer, task) = match result {
                    Ok(task) => (
                        json!({"state": "complete", "operation": "open_project", "project": self.project.value()}),
                        task,
                    ),
                    Err(error) => {
                        self.status = tr_args("Project not opened: {error}", &[("error", &error)]);
                        (
                            json!({"state": "failed", "operation": "open_project", "error": error}),
                            Task::none(),
                        )
                    }
                };
                self.finish_project_job(job, answer);
                task
            }
            ProjectAction::Saved(result, mut notes, job) => {
                self.project.pending = false;
                let current = !std::mem::take(&mut self.project.left);
                let answer = match result {
                    Ok(saved) if !current => {
                        // A new workspace was started meanwhile.
                        json!({"state": "complete", "operation": "save_project", "written": saved.written})
                    }
                    Ok(saved) => {
                        let Saved {
                            open,
                            checksums,
                            notes: more,
                            written,
                        } = *saved;
                        notes.extend(more);
                        self.status = tr_args(
                            if written {
                                key("Project saved: {name}")
                            } else {
                                key("Project {name} has no changes to save")
                            },
                            &[("name", &display_name(&open.path))],
                        );
                        for note in &notes {
                            self.status.push_str(" · ");
                            self.status.push_str(note);
                        }
                        remember(&open.id, &open.document);
                        self.project.checksums = checksums;
                        let was = self.project.open.as_ref();
                        if was.is_none_or(|was| was.document.workspace != open.document.workspace) {
                            self.project.layout_shown = Some(open.document.workspace.clone());
                        }
                        self.project.open = Some(open);
                        json!({"state": "complete", "operation": "save_project", "written": written,
                               "notes": notes, "project": self.project.value()})
                    }
                    Err(error) => self.project_save_error(error),
                };
                self.finish_project_job(job, answer);
                Task::none()
            }
        }
    }

    fn project_save_error(&mut self, error: String) -> Value {
        self.status = tr_args("Project not saved: {error}", &[("error", &error)]);
        json!({"state": "failed", "operation": "save_project", "error": error})
    }

    fn finish_project_job(&mut self, job: Option<String>, answer: Value) {
        if let Some(entry) = job.and_then(|job| self.api_jobs.get_mut(&job)) {
            *entry = answer;
        }
    }

    /// Read a project on a worker thread: every scan is compared with its
    /// checksum first.
    pub(crate) fn open_project(&mut self, path: PathBuf, job: Option<String>) -> Task<Message> {
        if self.project.pending {
            let busy = "another project is being opened or saved".to_owned();
            return self.update_project_result(Err(busy), job);
        }
        self.project.pending = true;
        self.status = tr_args(
            "Checking the scans of {name}…",
            &[("name", &display_name(&path))],
        );
        let checksums = self.project.checksums.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || file::open(&path, checksums).map(Box::new))
                    .await
                    .map_err(|error| error.to_string())?
            },
            move |result| Message::Project(ProjectAction::Opened(result, job.clone())),
        )
    }

    /// Answer a request to open that was refused, while another one runs.
    fn update_project_result(
        &mut self,
        result: Result<(), String>,
        job: Option<String>,
    ) -> Task<Message> {
        if let Err(error) = result {
            self.status = error.clone();
            self.finish_project_job(job, json!({"state": "failed", "error": error}));
        }
        Task::none()
    }

    /// Open the project among the chosen paths. Several, or one with other
    /// files, are not one project.
    pub(crate) fn open_project_among(&mut self, paths: &[PathBuf]) -> Option<Task<Message>> {
        let project = paths.iter().find(|path| is_project(path))?.clone();
        if paths.len() > 1 {
            self.status = tr("Open one project at a time, without other files").into();
            return Some(Task::none());
        }
        Some(self.open_project(project, None))
    }

    pub(crate) fn api_open_project(
        &mut self,
        path: PathBuf,
        reply: Sender<Value>,
    ) -> Task<Message> {
        if self.project.pending {
            let _ = reply
                .send(json!({"ok": false, "error": "another project is being opened or saved"}));
            return Task::none();
        }
        let job = self.record_api_job(json!({"state": "running", "operation": "open_project"}));
        let _ = reply.send(json!({"ok": true, "accepted": true, "path": path, "job_id": job}));
        self.open_project(path, Some(job))
    }

    pub(crate) fn api_save_project(
        &mut self,
        path: Option<PathBuf>,
        overwrite: bool,
    ) -> (Value, Task<Message>) {
        let refuse = |error: &str| (json!({"ok": false, "error": error}), Task::none());
        let path = match path.or_else(|| self.project.open.as_ref().map(|open| open.path.clone())) {
            Some(path) if path.is_absolute() && is_project(&path) => path,
            Some(_) => return refuse("save_project requires an absolute .ifcx destination"),
            None => return refuse("no project is open; give the path of a new one"),
        };
        if let Err(error) = self.project_document() {
            return refuse(&error);
        }
        let job = self.record_api_job(json!({"state": "running", "operation": "save_project"}));
        let task = self.save_project(path.clone(), Some(job.clone()), overwrite);
        (
            json!({"ok": true, "accepted": true, "path": path, "job_id": job}),
            task,
        )
    }

    fn save_project(
        &mut self,
        path: PathBuf,
        job: Option<String>,
        overwrite: bool,
    ) -> Task<Message> {
        let (document, notes) = match self.project_document() {
            Ok(found) => found,
            Err(error) => {
                let answer = self.project_save_error(error);
                self.finish_project_job(job, answer);
                return Task::none();
            }
        };
        let beside = self.project_beside(&document);
        self.project.pending = true;
        self.project.left = false;
        self.status = tr_args("Saving project {name}…", &[("name", &display_name(&path))]);
        let section = self.project_section();
        let open = self.project.open.clone();
        let checksums = self.project.checksums.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    file::save(
                        &path, document, section, open, checksums, &beside, overwrite,
                    )
                    .map(Box::new)
                })
                .await
                .map_err(|error| error.to_string())?
            },
            move |result| {
                Message::Project(ProjectAction::Saved(result, notes.clone(), job.clone()))
            },
        )
    }

    /// The scan work a save of `document` writes beside the project.
    fn project_beside(&self, document: &Document) -> file::Beside {
        file::Beside {
            masks: self.project_masks(document),
            meshes: self.project_meshes(document),
            colours: self.project_colours(document),
            faces: self.project_faces(document),
            textures: self.project_textures(document),
        }
    }

    /// The textures of the meshes of the scans of `document`, as the window
    /// has them.
    fn project_textures(&self, document: &Document) -> file::Textures {
        document
            .scans
            .iter()
            .filter(|scan| scan.texture.is_some())
            .filter_map(|scan| {
                let source = camera_views::source_key(&scan.path);
                let entry = self
                    .clouds
                    .iter()
                    .find(|entry| camera_views::source_key(&entry.cloud.path) == source)?;
                Some((scan.id.clone(), Arc::clone(mesh_texture(entry)?)))
            })
            .collect()
    }

    /// The checksum of the file of a texture of the window. It is worked out
    /// once; those of textures that are gone are forgotten.
    fn texture_sum(&self, texture: &Arc<BakedTexture>) -> String {
        let mut sums = self.project.texture_sums.borrow_mut();
        sums.retain(|(known, _)| Arc::strong_count(known) > 1);
        if let Some((_, sum)) = sums.iter().find(|(known, _)| Arc::ptr_eq(known, texture)) {
            return sum.clone();
        }
        let sum = mesh_file::checksum_written(|mut to| texture_file::write(texture, &mut to));
        sums.push((Arc::clone(texture), sum.clone()));
        sum
    }

    /// The faces of the scan at `index` as a project keeps them. `id` gives
    /// the path of the node of a scan of the window.
    fn kept_faces(
        &self,
        index: usize,
        id: impl Fn(usize) -> Option<String>,
    ) -> Option<(faces_file::Kept, bool)> {
        let layer = self.faces_to_keep(index)?;
        let kept = faces_file::Kept {
            surfaces: layer.surfaces,
            seconds: layer.seconds,
            scans: layer.scans.into_iter().filter_map(id).collect(),
            outdated: layer
                .outdated
                .map(|(reason, scan)| faces_file::Outdated { reason, scan }),
        };
        Some((kept, layer.visible))
    }

    /// The faces of the scans of `document`, as the window has them.
    fn project_faces(&self, document: &Document) -> file::Faces {
        let id = |index: usize| {
            let source = camera_views::source_key(&self.clouds.get(index)?.cloud.path);
            document
                .scans
                .iter()
                .find(|scan| camera_views::source_key(&scan.path) == source)
                .map(|scan| scan.id.clone())
        };
        (0..self.clouds.len())
            .filter_map(|index| {
                let scan = id(index)?;
                document
                    .scans
                    .iter()
                    .find(|known| known.id == scan)?
                    .faces
                    .as_ref()?;
                Some((scan, self.kept_faces(index, id)?.0))
            })
            .collect()
    }

    /// The checksum of the file of faces of the window. It is worked out
    /// once; those of faces that are gone are forgotten.
    fn face_sum(&self, kept: &faces_file::Kept) -> Result<String, String> {
        let rest = format!(
            "{:?} {:?} {}",
            kept.scans,
            kept.outdated,
            kept.seconds.to_bits()
        );
        let mut sums = self.project.face_sums.borrow_mut();
        // Faces that only this list still holds belong to no scan.
        sums.retain(|(known, _, _)| Arc::strong_count(known) > 1);
        if let Some((_, _, sum)) = sums
            .iter()
            .find(|(known, said, _)| Arc::ptr_eq(known, &kept.surfaces) && *said == rest)
        {
            return Ok(sum.clone());
        }
        let sum = mesh_file::checksum_of(&kept.bytes()?);
        sums.push((Arc::clone(&kept.surfaces), rest, sum.clone()));
        Ok(sum)
    }

    /// The photo colours of the scans of `document`, as the window has them.
    fn project_colours(&self, document: &Document) -> Colours {
        document
            .scans
            .iter()
            .filter(|scan| scan.colours.is_some())
            .filter_map(|scan| {
                let source = camera_views::source_key(&scan.path);
                let entry = self
                    .clouds
                    .iter()
                    .find(|entry| camera_views::source_key(&entry.cloud.path) == source)?;
                Some((scan.id.clone(), Arc::clone(photo_colours(entry)?)))
            })
            .collect()
    }

    /// The checksum of the file of photo colours of the window. It is worked
    /// out once; those of colours that are gone are forgotten.
    fn colour_sum(&self, colours: &Arc<PointColours>) -> String {
        let mut sums = self.project.colour_sums.borrow_mut();
        sums.retain(|(known, _)| {
            self.clouds.iter().any(|entry| {
                entry
                    .colours
                    .as_ref()
                    .is_some_and(|colours| Arc::ptr_eq(colours, known))
            })
        });
        if let Some((_, sum)) = sums.iter().find(|(known, _)| Arc::ptr_eq(known, colours)) {
            return sum.clone();
        }
        let sum = mesh_file::checksum_written(|mut to| colours.write(&mut to));
        sums.push((Arc::clone(colours), sum.clone()));
        sum
    }

    /// The meshes of the scans of `document`, as the window has them.
    fn project_meshes(&self, document: &Document) -> Meshes {
        document
            .scans
            .iter()
            .filter(|scan| scan.mesh.is_some())
            .filter_map(|scan| {
                let source = camera_views::source_key(&scan.path);
                let entry = self
                    .clouds
                    .iter()
                    .find(|entry| camera_views::source_key(&entry.cloud.path) == source)?;
                Some((scan.id.clone(), Arc::clone(generated_mesh(entry)?)))
            })
            .collect()
    }

    /// The checksum of the file of a mesh of the window. It is worked out
    /// once; those of meshes that are gone are forgotten.
    fn mesh_sum(&self, mesh: &Arc<MeshGeometry>) -> String {
        let mut sums = self.project.mesh_sums.borrow_mut();
        sums.retain(|(known, _)| {
            self.clouds.iter().any(|entry| {
                entry
                    .mesh
                    .as_ref()
                    .is_some_and(|mesh| Arc::ptr_eq(mesh, known))
            })
        });
        if let Some((_, sum)) = sums.iter().find(|(known, _)| Arc::ptr_eq(known, mesh)) {
            return sum.clone();
        }
        let sum = mesh_file::checksum(mesh);
        sums.push((Arc::clone(mesh), sum.clone()));
        sum
    }

    /// The deleted points of the scans of `document`, as the window has them.
    fn project_masks(&self, document: &Document) -> Masks {
        document
            .scans
            .iter()
            .filter(|scan| scan.deletions.is_some())
            .filter_map(|scan| {
                let source = camera_views::source_key(&scan.path);
                let entry = self
                    .clouds
                    .iter()
                    .find(|entry| camera_views::source_key(&entry.cloud.path) == source)?;
                let mask = entry.deleted.as_ref()?;
                Some((
                    scan.id.clone(),
                    (entry.cloud.total_points, Arc::clone(mask)),
                ))
            })
            .collect()
    }

    /// The project keeps the box the user can turn back on. A fresh workspace
    /// with the whole model in view has no section to write.
    fn project_section(&self) -> Option<SectionBox> {
        if !self.section_enabled
            && self.section_rotation == 0.0
            && self.section_min_percent == [0.0; 3]
            && self.section_max_percent == [100.0; 3]
            && self
                .section_reference_bounds
                .is_none_or(|bounds| Some(bounds) == crate::combined_bounds(&self.clouds))
        {
            return None;
        }
        let shape = self.section_shape()?;
        Some(SectionBox {
            enabled: self.section_enabled,
            rotation: self.section_rotation,
            min: shape.bounds.min,
            max: shape.bounds.max,
        })
    }

    /// The project as the window has it now, without the checksums, and what
    /// it leaves out. An error says why saving would lose something.
    fn project_document(&self) -> Result<(Document, Vec<String>), String> {
        if self.project.pending {
            return Err("another project is being opened or saved".into());
        }
        let filled = !self.clouds.is_empty()
            || self.project.alone
            || matches!(&self.project.open, Some(open) if open.document.scans.is_empty());
        if !filled {
            return Err("open a scan first".into());
        }
        if !self.imports.is_empty() {
            return Err("wait until the scans are loaded".into());
        }
        if !self.project.waiting.is_empty() {
            return Err(format!(
                "{} of the project did not open",
                named(
                    self.project
                        .waiting
                        .iter()
                        .map(|scan| scan.relative.as_str())
                )
            ));
        }
        let empty = Document::default();
        let was = self
            .project
            .open
            .as_ref()
            .map_or(&empty, |open| &open.document);
        let mut notes = Vec::new();
        let mut slot = was
            .scans
            .iter()
            .map(|scan| scan.slot + 1)
            .max()
            .unwrap_or(0);
        let mut document = Document::default();
        let mut sources = HashSet::new();
        for entry in &self.clouds {
            let path = &entry.cloud.path;
            let name = display_name(path);
            let source = camera_views::source_key(path);
            if !sources.insert(source.clone()) {
                return Err(format!("{name} is open twice"));
            }
            let known = was
                .scans
                .iter()
                .find(|scan| camera_views::source_key(&scan.path) == source);
            let deleted = entry.deleted.as_deref().filter(|mask| mask.count > 0);
            let mesh = generated_mesh(entry).map(|mesh| {
                let (triangles, sum) = (mesh.triangles.len() as u64, self.mesh_sum(mesh));
                move |scan: &str| MeshFile::of(scan, triangles, &sum, entry.mesh_visible)
            });
            let colours = photo_colours(entry).map(|colours| {
                let (points, sum) = (colours.len(), self.colour_sum(colours));
                move |scan: &str| ColourFile::of(scan, points, &sum)
            });
            let texture = mesh_texture(entry).map(|texture| {
                let (pages, sum) = (u64::from(texture.report.pages), self.texture_sum(texture));
                move |scan: &str| TextureFile::of(scan, pages, &sum, entry.texture_visible)
            });
            document.scans.push(match known {
                Some(scan) => Scan {
                    transform: entry.transform,
                    visible: entry.visible,
                    deletions: deleted.map(|mask| Deletions::of(&scan.id, mask)),
                    mesh: mesh.map(|named| named(&scan.id)),
                    colours: colours.map(|named| named(&scan.id)),
                    faces: None,
                    texture: texture.map(|named| named(&scan.id)),
                    ..scan.clone()
                },
                None => {
                    slot += 1;
                    let id = camera_views::new_guid();
                    Scan {
                        deletions: deleted.map(|mask| Deletions::of(&id, mask)),
                        mesh: mesh.map(|named| named(&id)),
                        colours: colours.map(|named| named(&id)),
                        faces: None,
                        texture: texture.map(|named| named(&id)),
                        id,
                        slot: slot - 1,
                        path: path.clone(),
                        relative: String::new(),
                        sha256: String::new(),
                        transform: entry.transform,
                        visible: entry.visible,
                    }
                }
            });
        }
        // The faces name the scans that took part, so they come once every
        // scan has its node. The scans are still in the order of the window.
        let ids: Vec<String> = document.scans.iter().map(|scan| scan.id.clone()).collect();
        for index in 0..ids.len() {
            let Some((kept, visible)) = self.kept_faces(index, |scan| ids.get(scan).cloned())
            else {
                continue;
            };
            let sum = self.face_sum(&kept).map_err(|error| {
                format!(
                    "the detected faces of {} cannot be saved: {error}",
                    display_name(&self.clouds[index].cloud.path)
                )
            })?;
            document.scans[index].faces =
                Some(FaceFile::of(&ids[index], kept.count(), &sum, visible));
        }
        // The file lists them by their slots.
        document.scans.sort_by_key(|scan| scan.slot);
        let gone = was.scans.len()
            - document
                .scans
                .iter()
                .filter(|scan| was.scans.iter().any(|known| known.id == scan.id))
                .count();
        if gone > 0 {
            notes.push(format!(
                "closed scans were taken out of the project with their views: {gone}"
            ));
        }
        document.views = self
            .views
            .list
            .iter()
            .filter(|view| sources.contains(&view.source))
            .cloned()
            .collect();
        for drawing in &self.drawing_view.saved {
            let inside = drawing
                .sources
                .iter()
                .filter(|source| sources.contains(*source))
                .count();
            if inside == drawing.sources.len() {
                document.drawings.push(drawing.clone());
            } else if was.drawings.iter().any(|known| known.guid == drawing.guid) {
                return Err(format!(
                    "drawing {} of the project was made from a scan that is not open; open the scan or delete the drawing",
                    drawing.name
                ));
            } else if inside > 0 {
                notes.push(format!(
                    "drawing {} was left out: it was also made from a scan that is not open",
                    drawing.name
                ));
            }
        }
        for sheet in &self.layouts.list {
            let inside = |guid: &str| {
                document.views.iter().any(|view| view.guid == guid)
                    || document.drawings.iter().any(|drawing| drawing.guid == guid)
            };
            let exists = |guid: &str| {
                self.views.list.iter().any(|view| view.guid == guid)
                    || self
                        .drawing_view
                        .saved
                        .iter()
                        .any(|drawing| drawing.guid == guid)
            };
            let foreign = sheet
                .viewports
                .iter()
                .any(|viewport| !inside(&viewport.guid) && exists(&viewport.guid));
            let linked = sheet
                .viewports
                .iter()
                .any(|viewport| inside(&viewport.guid));
            let known = was.sheets.iter().any(|known| known.guid == sheet.guid);
            if known && foreign {
                return Err(format!(
                    "sheet {} of the project shows a view or drawing of a scan that is not open",
                    sheet.caption()
                ));
            } else if known || (linked && !foreign) {
                document.sheets.push(sheet.clone());
            } else if linked {
                notes.push(format!(
                    "sheet {} was left out: it also shows a scan that is not open",
                    sheet.caption()
                ));
            } else if sheet.viewports.is_empty() {
                notes.push(format!(
                    "sheet {} was left out: it shows nothing of the project yet",
                    sheet.caption()
                ));
            }
        }
        let section = self.project_section();
        document.section = match &self.project.open {
            Some(open) if open.section == section => open.document.section,
            _ => section,
        };
        document.classes = self.class_visibility;
        document.measurement = self.measure.current.clone();
        document.workspace = self.project_layout(&document, was);
        Ok((document, notes))
    }

    /// The layout of the window as `document` keeps it.
    fn window_layout_of(&self, document: &Document) -> Option<workspace::WorkspaceData> {
        workspace::WorkspaceData::of(
            &self.window_layout(),
            |path| {
                let source = camera_views::source_key(path);
                document
                    .scans
                    .iter()
                    .find(|scan| camera_views::source_key(&scan.path) == source)
                    .map(|scan| scan.id.clone())
            },
            |guid| {
                document.views.iter().any(|view| view.guid == guid)
                    || document.drawings.iter().any(|drawing| drawing.guid == guid)
                    || document.sheets.iter().any(|sheet| sheet.guid == guid)
            },
        )
    }

    /// The layout a save of `document` writes: that of the project while the
    /// window still shows it, or is still putting it back.
    fn project_layout(
        &self,
        document: &Document,
        was: &Document,
    ) -> Option<workspace::WorkspaceData> {
        if self.project.open.is_some() && self.project.layout_shown.is_none() {
            return was.workspace.clone();
        }
        let now = self.window_layout_of(document);
        let same = match (&now, &self.project.layout_shown) {
            (Some(now), Some(Some(shown))) => now.same(shown),
            (None, Some(None)) => true,
            _ => false,
        };
        if same {
            was.workspace.clone()
        } else {
            now
        }
    }

    /// The window has the layout of the project now, as far as it can.
    pub(crate) fn project_layout_shown(&mut self) {
        let shown = self
            .project
            .open
            .as_ref()
            .map(|open| self.window_layout_of(&open.document));
        self.project.layout_shown = shown;
    }

    /// What opening another project would throw away.
    fn unsaved_project_work(&self) -> Option<String> {
        let Some(open) = &self.project.open else {
            if !self.clouds.is_empty() && self.class_visibility != Default::default() {
                return Some("some classification codes are hidden; save the workspace or show all classes first".into());
            }
            if !self.clouds.is_empty() && self.project_section().is_some() {
                return Some(
                    "the workspace has a section box; save the workspace or start a new one first"
                        .into(),
                );
            }
            if self.measure.current.is_some() {
                return Some(
                    "the workspace has a measurement; save it or clear the measurement first"
                        .into(),
                );
            }
            if let Some(entry) = self
                .clouds
                .iter()
                .find(|entry| photo_colours(entry).is_some())
            {
                return Some(format!(
                    "{} has colours from photos; save a project or remove the colours first",
                    display_name(&entry.cloud.path)
                ));
            }
            if let Some(entry) = self.clouds.iter().find(|entry| entry.faces.is_some()) {
                return Some(format!(
                    "faces were detected in {}; save a project or clear the faces first",
                    display_name(&entry.cloud.path)
                ));
            }
            if let Some(entry) = self
                .clouds
                .iter()
                .find(|entry| generated_mesh(entry).is_some())
            {
                return Some(format!(
                    "a mesh was made of {}; save a project or export the mesh first",
                    display_name(&entry.cloud.path)
                ));
            }
            if let Some(entry) = self.clouds.iter().find(|entry| entry.deleted_count() > 0) {
                return Some(format!(
                    "points were deleted in {}; save a project or undo the deletion first",
                    display_name(&entry.cloud.path)
                ));
            }
            return self
                .clouds
                .iter()
                .find(|entry| !entry.transform.is_identity())
                .map(|entry| {
                    format!(
                        "{} was moved or scaled; save a project or start a new workspace first",
                        display_name(&entry.cloud.path)
                    )
                });
        };
        let same = self
            .project_document()
            .is_ok_and(|(document, _)| state::same_work(&open.document, &document));
        (!same).then(|| {
            format!(
                "{} has changes; save it or start a new workspace first",
                display_name(&open.path)
            )
        })
    }

    /// Take over a project that was read: its views, drawings and sheets, and
    /// its scans in place of those that are open.
    fn adopt_project(&mut self, loaded: Loaded) -> Result<Task<Message>, String> {
        if let Some(work) = self.unsaved_project_work() {
            return Err(work);
        }
        let Loaded {
            open,
            checksums,
            masks,
            meshes,
            colours,
            faces,
            textures,
        } = loaded;
        let document = &open.document;
        let known = read_known().remove(&open.id).unwrap_or_default();
        let mut views = merged(
            &self.views.list,
            &document.views,
            &known,
            |view| &view.guid,
            document::view_print,
            |view, all| SavedView {
                guid: camera_views::new_guid(),
                name: camera_views::free_view_name(all, &view.source, &view.name),
                snapshot_due: true,
                ..view.clone()
            },
        );
        let mut drawings = merged(
            &self.drawing_view.saved,
            &document.drawings,
            &known,
            |drawing| &drawing.guid,
            document::drawing_print,
            |drawing, all| SavedDrawing {
                guid: camera_views::new_guid(),
                name: saved_drawings::free_name(all, &drawing.sources, &drawing.name),
                ..drawing.clone()
            },
        );
        let sheets = merged(
            &self.layouts.list,
            &document.sheets,
            &known,
            |sheet| &sheet.guid,
            document::sheet_print,
            |sheet, _| Layout {
                guid: camera_views::new_guid(),
                ..sheet.clone()
            },
        );
        // Names tell the views of a scan apart, so one made here gives way.
        for index in 0..views.len() {
            let view = &views[index];
            if !document.views.iter().any(|other| other.guid == view.guid)
                && document.views.iter().any(|other| {
                    other.source == view.source && other.name.eq_ignore_ascii_case(&view.name)
                })
            {
                views[index].name = camera_views::free_view_name(&views, &view.source, &view.name);
            }
        }
        for index in 0..drawings.len() {
            let drawing = &drawings[index];
            if !document
                .drawings
                .iter()
                .any(|other| other.guid == drawing.guid)
                && document.drawings.iter().any(|other| {
                    other.name.eq_ignore_ascii_case(&drawing.name)
                        && other.sources.iter().any(|source| drawing.uses(source))
                })
            {
                drawings[index].name =
                    saved_drawings::free_name(&drawings, &drawing.sources, &drawing.name);
            }
        }
        for scan in &document.scans {
            let source = camera_views::source_key(&scan.path);
            if views.iter().filter(|view| view.source == source).count()
                > camera_views::MAX_VIEWS_PER_SOURCE
            {
                return Err(format!("there are too many views of {}", scan.relative));
            }
        }
        if sheets.len() > crate::layouts::model::MAX_SHEETS {
            return Err("there are too many sheets on this computer".into());
        }

        // Written before anything in the window changes.
        let store = |error: std::io::Error| format!("the views could not be stored: {error}");
        camera_views::save(&views).map_err(store)?;
        saved_drawings::save(&drawings).map_err(store)?;
        crate::layouts::model::save(&sheets).map_err(store)?;
        remember(&open.id, document);
        self.views.list = views;
        self.drawing_view.replace_saved(drawings);
        self.layouts.list = sheets;
        self.layouts.annotations_changed();

        let sources: Vec<PathBuf> = document
            .scans
            .iter()
            .map(|scan| camera_views::source_key(&scan.path))
            .collect();
        let others = (0..self.clouds.len())
            .filter(|index| {
                !sources.contains(&camera_views::source_key(&self.clouds[*index].cloud.path))
            })
            .collect();
        let mut tasks = vec![self.remove_clouds(others)];
        let here: Vec<PathBuf> = self
            .open_scan_paths()
            .iter()
            .map(|path| camera_views::source_key(path))
            .collect();
        self.status = tr_args(
            "Opening project {name}…",
            &[("name", &display_name(&open.path))],
        );
        self.project.waiting = document.scans.clone();
        self.project.opening = true;
        self.project.checksums = checksums;
        self.project.masks = masks;
        self.project.meshes = meshes;
        self.project.colours = colours;
        self.project.faces = faces;
        self.project.textures = textures;
        let missing: Vec<PathBuf> = document
            .scans
            .iter()
            .zip(&sources)
            .filter(|(_, source)| !here.contains(source))
            .map(|(scan, _)| scan.path.clone())
            .collect();
        self.project.open = Some(open);
        self.project.layout_shown = None;
        for path in missing {
            tasks.push(self.load(path));
        }
        Ok(Task::batch(tasks))
    }

    /// Give the scans of the project their place once they are loaded, and
    /// then the section box and the measurement.
    pub(crate) fn settle_project(&mut self) -> Task<Message> {
        if self.project.waiting.is_empty() && !self.project.opening {
            return Task::none();
        }
        let waiting = std::mem::take(&mut self.project.waiting);
        let mut wrong = None;
        for scan in waiting {
            let loading = self.imports.values().any(|job| job.path == scan.path);
            let entry = self.clouds.iter_mut().find(|entry| {
                !loading
                    && !entry.las_preview_pending
                    && camera_views::source_key(&entry.cloud.path)
                        == camera_views::source_key(&scan.path)
            });
            match entry {
                Some(entry) => {
                    entry.transform = scan.transform;
                    entry.visible = scan.visible;
                    match self.project.masks.remove(&scan.id) {
                        Some((total, _)) if total != entry.cloud.total_points => {
                            wrong = Some(format!(
                                "the deleted points of {} are for another number of points",
                                scan.relative
                            ));
                        }
                        mask => {
                            entry.deleted = mask.map(|(_, mask)| mask);
                            entry.selection = None;
                        }
                    }
                    match self.project.colours.remove(&scan.id) {
                        Some(colours) if colours.total() != entry.cloud.total_points => {
                            wrong = Some(format!(
                                "the photo colours of {} are for another number of points",
                                scan.relative
                            ));
                        }
                        Some(colours) => entry.colours = Some(colours),
                        None => {}
                    }
                    if let Some((mesh, topology)) = self.project.meshes.remove(&scan.id) {
                        entry.mesh = Some(mesh);
                        entry.mesh_from_file = false;
                        entry.mesh_topology = Some(topology);
                        entry.mesh_visible = scan.mesh.as_ref().is_none_or(|named| named.visible);
                        entry.texture = self.project.textures.remove(&scan.id).map(|texture| {
                            // Pages wider than this graphics device takes
                            // are shown narrower.
                            let most = crate::gpu_viewport::texture_max_page_side();
                            if texture.pixels.side <= most {
                                return texture;
                            }
                            Arc::new(texture_file::fitted(&texture, most))
                        });
                        entry.texture_visible = entry.texture.is_some()
                            && scan.texture.as_ref().is_some_and(|named| named.visible)
                            && crate::gpu_viewport::texture_supported() != Some(false);
                    }
                    self.revision += 1;
                }
                None => self.project.waiting.push(scan),
            }
        }
        if let Some(error) = wrong {
            // Never a project that would be saved without its deletions or
            // its photo colours.
            self.close_project();
            self.status = tr_args("Project not opened: {error}", &[("error", &error)]);
            return Task::none();
        }
        if !self.project.waiting.is_empty() {
            return Task::none();
        }
        self.project.opening = false;
        // Scans are read side by side, and the first to be ready is another
        // one every time. What names a scan by its place needs one order.
        let order: Vec<PathBuf> = match (&self.project.taking_back, &self.project.open) {
            (Some(document), _) => &document.scans[..],
            (None, Some(open)) => &open.document.scans[..],
            (None, None) => &[],
        }
        .iter()
        .map(|scan| camera_views::source_key(&scan.path))
        .collect();
        self.order_clouds(&order);
        if let Some(document) = self.project.taking_back.clone() {
            if let Err(error) = self.restore_project_faces() {
                self.status = error;
            }
            self.project.taking_back = None;
            self.restore_project_section(document.section);
            self.class_visibility = document.classes;
            self.measure.current = document.measurement;
            let shown = self.project_section();
            if let Some(open) = &mut self.project.open {
                if open.document.section == document.section {
                    open.section = shown;
                }
            }
            if let Some(then) = self.project.active_then.take() {
                let then = camera_views::source_key(&then);
                self.active = self
                    .clouds
                    .iter()
                    .position(|entry| camera_views::source_key(&entry.cloud.path) == then);
            }
            self.revision += 1;
            return self.schedule_detail();
        }
        let Some((section, measurement, classes, name)) = self.project.open.as_ref().map(|open| {
            (
                open.document.section,
                open.document.measurement.clone(),
                open.document.classes,
                display_name(&open.path).to_string(),
            )
        }) else {
            return Task::none();
        };
        if let Err(error) = self.restore_project_faces() {
            // Never a project that would be saved without its faces.
            self.close_project();
            self.status = tr_args("Project not opened: {error}", &[("error", &error)]);
            return Task::none();
        }
        self.restore_project_section(section);
        if let Some(draft) = measurement.as_ref().filter(|value| !value.finished) {
            self.activate_measure(draft.mode);
        } else {
            self.measure.mode = None;
        }
        self.class_visibility = classes;
        self.measure.current = measurement;
        let shown = self.project_section();
        if let Some(open) = &mut self.project.open {
            open.section = shown;
        }
        self.frame_new_scene();
        self.revision += 1;
        self.status = tr_args("Project opened: {name}", &[("name", &name)]);
        let layout = self.restore_project_layout();
        Task::batch([layout, self.schedule_detail()])
    }

    /// Put the scans in the order of the project; others stay behind them.
    fn order_clouds(&mut self, order: &[PathBuf]) {
        let place = |entry: &crate::CloudEntry| {
            let source = camera_views::source_key(&entry.cloud.path);
            order
                .iter()
                .position(|known| *known == source)
                .unwrap_or(order.len())
        };
        if self.clouds.iter().map(place).is_sorted() {
            return;
        }
        let known = |studio: &Self, index: usize| {
            let entry = studio.clouds.get(index)?;
            Some(Arc::clone(&entry.load_identity))
        };
        let active = self.active.and_then(|index| known(self, index));
        let station = self
            .walk_station
            .and_then(|(index, station)| Some((known(self, index)?, station)));
        self.clouds.sort_by_key(place);
        let at = |studio: &Self, identity: &Arc<pointcloud_core::PointCloud>| {
            studio
                .clouds
                .iter()
                .position(|entry| Arc::ptr_eq(&entry.load_identity, identity))
        };
        self.active = active.and_then(|identity| at(self, &identity));
        self.walk_station =
            station.and_then(|(identity, station)| Some((at(self, &identity)?, station)));
        self.revision += 1;
    }

    /// Arrange the window as the project says, when it does.
    fn restore_project_layout(&mut self) -> Task<Message> {
        let state = self.project.open.as_ref().and_then(|open| {
            let workspace = open.document.workspace.as_ref()?;
            Some(workspace.state(
                |id| {
                    let scan = open.document.scans.iter().find(|scan| scan.id == id)?;
                    let source = camera_views::source_key(&scan.path);
                    self.clouds
                        .iter()
                        .map(|entry| &entry.cloud.path)
                        .find(|path| camera_views::source_key(path) == source)
                        .cloned()
                },
                // The photos of a scan are read after the scan.
                |tab| {
                    matches!(tab, TabId::Photo(_) | TabId::StationPhoto(_)) || self.tab_exists(tab)
                },
            ))
        });
        match state {
            Some(Ok(state)) => self.take_window_layout(state),
            Some(Err(error)) => {
                self.status = error;
                self.project_layout_shown();
                Task::none()
            }
            None => {
                self.project_layout_shown();
                Task::none()
            }
        }
    }

    /// Give the scans the faces the project kept for them, once every scan
    /// has its place and its points.
    fn restore_project_faces(&mut self) -> Result<(), String> {
        let faces = std::mem::take(&mut self.project.faces);
        if faces.is_empty() {
            return Ok(());
        }
        let scans = match (&self.project.taking_back, &self.project.open) {
            (Some(document), _) => document.scans.clone(),
            (None, Some(open)) => open.document.scans.clone(),
            (None, None) => Vec::new(),
        };
        let at = |id: &String| {
            let scan = scans.iter().find(|scan| scan.id == *id)?;
            let source = camera_views::source_key(&scan.path);
            self.clouds
                .iter()
                .position(|entry| camera_views::source_key(&entry.cloud.path) == source)
        };
        let mut layers = Vec::new();
        for (id, kept) in faces {
            let scan = scans.iter().find(|scan| scan.id == id);
            let (Some(scan), Some(index)) = (scan, at(&id)) else {
                continue;
            };
            let took_part: Vec<Option<usize>> = kept.scans.iter().map(at).collect();
            // A scan that took part and is not in the project: the faces
            // are out of date, as they were when it was closed.
            let outdated = kept
                .outdated
                .map(|said| (said.reason, said.scan))
                .or_else(|| {
                    took_part
                        .iter()
                        .any(Option::is_none)
                        .then(|| ("scan".to_owned(), "a scan".to_owned()))
                });
            layers.push((
                index,
                scan.relative.clone(),
                crate::faces::KeptLayer {
                    surfaces: kept.surfaces,
                    seconds: kept.seconds,
                    scans: took_part.into_iter().flatten().collect(),
                    outdated,
                    visible: scan.faces.as_ref().is_none_or(|named| named.visible),
                },
            ));
        }
        for (index, name, layer) in layers {
            self.keep_faces(index, layer).map_err(|error| {
                format!("the detected faces of {name} could not be shown: {error}")
            })?;
        }
        Ok(())
    }

    fn restore_project_section(&mut self, section: Option<SectionBox>) {
        self.section_enabled = false;
        self.set_section_rotation_value(0.0);
        self.section_min_percent = [0.0; 3];
        self.section_max_percent = [100.0; 3];
        self.section_reference_bounds = None;
        self.section_exact_bounds = None;
        if let Some(section) = section {
            // The scans currently visible can be smaller than the saved box.
            if self.place_section(section.oriented()) {
                self.section_enabled = section.enabled;
            } else {
                self.apply_section(section);
            }
        }
        self.sync_section_coordinate_inputs();
    }

    /// Leave the project; its file stays as it was saved.
    pub(crate) fn close_project(&mut self) {
        self.restore_project_section(None);
        self.class_visibility = Default::default();
        self.project.open = None;
        self.project.waiting.clear();
        self.project.masks.clear();
        self.project.meshes.clear();
        self.project.colours.clear();
        self.project.faces.clear();
        self.project.textures.clear();
        self.project.layout_shown = None;
        self.project.taking_back = None;
        self.project.opening = false;
        // The answer of a save that is under way is no longer about this.
        self.project.left |= std::mem::take(&mut self.project.pending);
    }

    /// The file of the open project.
    pub(crate) fn project_path(&self) -> Option<PathBuf> {
        self.project.open.as_ref().map(|open| open.path.clone())
    }

    /// Whether there is a project to save.
    pub(crate) fn can_save_project(&self) -> bool {
        !self.clouds.is_empty() && !self.project.pending
    }

    /// The lines on the project on the Workspace page.
    pub(crate) fn project_lines(&self) -> Vec<String> {
        let mut lines = match &self.project.open {
            Some(open) => vec![
                display_name(&open.path).to_string(),
                match &open.schema {
                    Some(schema) => tr_args(
                        "OpenAEC schema of this file: {version}",
                        &[("version", schema)],
                    ),
                    None => tr("This file names no OpenAEC schema").to_owned(),
                },
            ],
            None => vec![tr("No project; the scans are open on their own").to_owned()],
        };
        lines.push(tr_args(
            "OpenAEC schema this version writes: {version}",
            &[("version", &SCHEMA_VERSION)],
        ));
        lines
    }
}
