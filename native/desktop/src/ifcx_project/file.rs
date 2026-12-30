//! Reading and writing the file of a project, away from the window: scans
//! can be large and lie on a network share.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use pointcloud_core::photo_colour::PointColours;
use pointcloud_core::{MeshGeometry, MeshTopology};
use serde_json::{json, Value};

use super::document::{self, Document};
use super::faces_file;
use super::mesh_file;
use super::texture_file;
use super::Open;
use crate::camera_views::SectionBox;
use crate::ifcx_scans;
use crate::mesh_texture_preview::BakedTexture;
use crate::selection::DeletionMask;

/// How often saving starts again when the file keeps changing meanwhile.
const TRIES: usize = 3;
const BOM: char = '\u{feff}';

/// The checksums worked out this session, each for a file of that length and
/// time of change.
pub type Checksums = HashMap<PathBuf, (u64, Option<SystemTime>, String)>;

/// The deleted points of scans, by the path of the node of each scan, with
/// the number of points of the scan they are for.
pub type Masks = HashMap<String, (u64, Arc<DeletionMask>)>;

/// The meshes made of scans, by the path of the node of each scan.
pub type Meshes = HashMap<String, Arc<MeshGeometry>>;

/// The meshes that were read, each with its open edges and parts counted.
pub type ReadMeshes = HashMap<String, (Arc<MeshGeometry>, MeshTopology)>;

/// The colours from photos of scans, by the path of the node of each scan.
pub type Colours = HashMap<String, Arc<PointColours>>;

/// The faces detected in scans, by the path of the node of each scan.
pub type Faces = HashMap<String, faces_file::Kept>;

/// The photo textures of the meshes of scans, by the path of the node of
/// each scan.
pub type Textures = HashMap<String, Arc<BakedTexture>>;

#[derive(Debug, Clone)]
pub struct Loaded {
    pub open: Open,
    pub checksums: Checksums,
    pub masks: Masks,
    pub meshes: ReadMeshes,
    pub colours: Colours,
    pub faces: Faces,
    pub textures: Textures,
}

#[derive(Debug, Clone)]
pub struct Saved {
    pub open: Open,
    pub checksums: Checksums,
    pub notes: Vec<String>,
    /// False when there was nothing to save.
    pub written: bool,
}

fn checksum(path: &Path, known: &mut Checksums) -> io::Result<String> {
    // Read before the points, so that a change during it is seen next time.
    let metadata = fs::metadata(path)?;
    let (length, changed) = (metadata.len(), metadata.modified().ok());
    if let Some((was_length, was_changed, sum)) = known.get(path) {
        if *was_length == length && changed.is_some() && *was_changed == changed {
            return Ok(sum.clone());
        }
    }
    let sum = ifcx_scans::digest(path)?;
    known.insert(path.to_path_buf(), (length, changed, sum.clone()));
    Ok(sum)
}

/// Where a file named from the folder of the project is.
fn beside(folder: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(folder.to_path_buf(), |path, part| path.join(part))
}

/// The deleted points of a scan as the project names them.
fn read_mask(
    folder: &Path,
    deletions: &document::Deletions,
) -> Result<(u64, Arc<DeletionMask>), String> {
    let bytes = fs::read(beside(folder, &deletions.file)).map_err(|error| error.to_string())?;
    let (mask, total) = DeletionMask::from_file(&bytes)?;
    if mask.count != deletions.points || format!("{:016x}", mask.digest()) != deletions.digest {
        return Err("it is not the file the project was saved with".into());
    }
    Ok((total, Arc::new(mask)))
}

/// The photo colours of a scan as the project names them.
fn read_colours(folder: &Path, named: &document::ColourFile) -> Result<PointColours, String> {
    let bytes = fs::read(beside(folder, &named.file)).map_err(|error| error.to_string())?;
    if mesh_file::checksum_of(&bytes) != named.sha256 {
        return Err("it is not the file the project was saved with".into());
    }
    let colours = PointColours::read(&bytes)?;
    if colours.len() != named.points {
        return Err("it has another number of colours than the project says".into());
    }
    Ok(colours)
}

/// Write the photo colours the project names beside it. A file is named
/// after its content, so one that is there already is the same.
fn write_colours(folder: &Path, document: &Document, colours: &Colours) -> Result<(), String> {
    for scan in &document.scans {
        let Some(named) = &scan.colours else {
            continue;
        };
        let path = beside(folder, &named.file);
        if fs::read(&path).is_ok_and(|bytes| mesh_file::checksum_of(&bytes) == named.sha256) {
            continue;
        }
        let colours = colours
            .get(&scan.id)
            .ok_or_else(|| format!("the photo colours of {} are not at hand", scan.relative))?;
        let result = || -> io::Result<()> {
            let file = tempfile::NamedTempFile::new_in(folder)?;
            let mut writer = io::BufWriter::new(file);
            colours.write(&mut writer)?;
            let file = writer
                .into_inner()
                .map_err(io::IntoInnerError::into_error)?;
            file.as_file().sync_all()?;
            file.persist(&path).map_err(|error| error.error)?;
            Ok(())
        };
        result().map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// The faces of a scan as the project names them.
fn read_faces(folder: &Path, named: &document::FaceFile) -> Result<faces_file::Kept, String> {
    let bytes = fs::read(beside(folder, &named.file)).map_err(|error| error.to_string())?;
    if mesh_file::checksum_of(&bytes) != named.sha256 {
        return Err("it is not the file the project was saved with".into());
    }
    let kept = faces_file::read(&bytes)?;
    if kept.count() != named.count {
        return Err("it has another number of faces than the project says".into());
    }
    Ok(kept)
}

/// Write the faces the project names beside it. A file is named after its
/// content, so one that is there already is the same.
fn write_faces(folder: &Path, document: &Document, faces: &Faces) -> Result<(), String> {
    for scan in &document.scans {
        let Some(named) = &scan.faces else {
            continue;
        };
        let path = beside(folder, &named.file);
        if fs::read(&path).is_ok_and(|bytes| mesh_file::checksum_of(&bytes) == named.sha256) {
            continue;
        }
        let kept = faces
            .get(&scan.id)
            .ok_or_else(|| format!("the detected faces of {} are not at hand", scan.relative))?;
        let result = || -> io::Result<()> {
            let file = tempfile::NamedTempFile::new_in(folder)?;
            let mut writer = io::BufWriter::new(file);
            kept.write(&mut writer)?;
            let file = writer
                .into_inner()
                .map_err(io::IntoInnerError::into_error)?;
            file.as_file().sync_all()?;
            file.persist(&path).map_err(|error| error.error)?;
            Ok(())
        };
        result().map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// The photo texture of the mesh of a scan as the project names it.
fn read_texture(
    folder: &Path,
    named: &document::TextureFile,
    mesh: Arc<MeshGeometry>,
) -> Result<BakedTexture, String> {
    let bytes = fs::read(beside(folder, &named.file)).map_err(|error| error.to_string())?;
    if mesh_file::checksum_of(&bytes) != named.sha256 {
        return Err("it is not the file the project was saved with".into());
    }
    let texture = texture_file::read(&bytes, mesh)?;
    if u64::from(texture.report.pages) != named.pages {
        return Err("it has another number of pages than the project says".into());
    }
    Ok(texture)
}

/// Write the textures the project names beside it. A file is named after its
/// content, so one that is there already is the same.
fn write_textures(folder: &Path, document: &Document, textures: &Textures) -> Result<(), String> {
    for scan in &document.scans {
        let Some(named) = &scan.texture else {
            continue;
        };
        let path = beside(folder, &named.file);
        if fs::read(&path).is_ok_and(|bytes| mesh_file::checksum_of(&bytes) == named.sha256) {
            continue;
        }
        let texture = textures.get(&scan.id).ok_or_else(|| {
            format!(
                "the texture of the mesh of {} is not at hand",
                scan.relative
            )
        })?;
        let result = || -> io::Result<()> {
            let file = tempfile::NamedTempFile::new_in(folder)?;
            let mut writer = io::BufWriter::new(file);
            texture_file::write(texture, &mut writer)?;
            let file = writer
                .into_inner()
                .map_err(io::IntoInnerError::into_error)?;
            file.as_file().sync_all()?;
            file.persist(&path).map_err(|error| error.error)?;
            Ok(())
        };
        result().map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// The mesh of a scan as the project names it.
fn read_mesh(folder: &Path, named: &document::MeshFile) -> Result<MeshGeometry, String> {
    let bytes = fs::read(beside(folder, &named.file)).map_err(|error| error.to_string())?;
    if mesh_file::checksum_of(&bytes) != named.sha256 {
        return Err("it is not the file the project was saved with".into());
    }
    let mesh = mesh_file::read(&bytes)?;
    if mesh.triangles.len() as u64 != named.triangles {
        return Err("it has another number of triangles than the project says".into());
    }
    Ok(mesh)
}

/// Write the meshes the project names beside it. A file is named after its
/// content, so one that is there already is the same.
fn write_meshes(folder: &Path, document: &Document, meshes: &Meshes) -> Result<(), String> {
    for scan in &document.scans {
        let Some(named) = &scan.mesh else {
            continue;
        };
        let path = beside(folder, &named.file);
        if fs::read(&path).is_ok_and(|bytes| mesh_file::checksum_of(&bytes) == named.sha256) {
            continue;
        }
        let mesh = meshes
            .get(&scan.id)
            .ok_or_else(|| format!("the mesh of {} is not at hand", scan.relative))?;
        let result = || -> io::Result<()> {
            let file = tempfile::NamedTempFile::new_in(folder)?;
            let mut writer = io::BufWriter::new(file);
            mesh_file::write(mesh, &mut writer)?;
            let file = writer
                .into_inner()
                .map_err(io::IntoInnerError::into_error)?;
            file.as_file().sync_all()?;
            file.persist(&path).map_err(|error| error.error)?;
            Ok(())
        };
        result().map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// Write the deleted points the project names beside it. A file is named
/// after its content, so one that is there already is the same.
fn write_masks(folder: &Path, document: &Document, masks: &Masks) -> Result<(), String> {
    for scan in &document.scans {
        let Some(deletions) = &scan.deletions else {
            continue;
        };
        let path = beside(folder, &deletions.file);
        if read_mask(folder, deletions).is_ok() {
            continue;
        }
        let (total, mask) = masks
            .get(&scan.id)
            .ok_or_else(|| format!("the deleted points of {} are not at hand", scan.relative))?;
        let result = || -> io::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            file.write_all(&mask.to_file(*total))?;
            file.as_file().sync_all()?;
            file.persist(&path).map_err(|error| error.error)?;
            Ok(())
        };
        result().map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

pub(crate) fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

/// The text of a file and whether it starts with a UTF-8 signature.
pub(crate) fn read(path: &Path) -> Result<(String, bool), String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(match text.strip_prefix(BOM) {
        Some(rest) => (rest.to_owned(), true),
        None => (text, false),
    })
}

fn opened(path: PathBuf, text: String, document: Document) -> Result<Open, String> {
    let file = parse(&text)?;
    let base = document.write(&file["header"], &file["imports"])?;
    Ok(Open {
        schema: document::schema_version(&file["imports"]),
        id: file["header"]["id"]
            .as_str()
            .map_or_else(|| path.display().to_string(), str::to_owned),
        path,
        text,
        base,
        section: document.section,
        document,
    })
}

/// Read a project and compare each of its scans with its checksum. A project
/// with a scan that is missing or that changed is not opened: its views and
/// drawings could lie beside the points.
pub fn open(path: &Path, mut checksums: Checksums) -> Result<Loaded, String> {
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    let folder = path.parent().ok_or("the project has no folder")?;
    let (text, _) = read(&path)?;
    let content = parse(&text)?;
    let document = Document::read(&content, folder)?;
    // A file of another program is a project without scans: saving puts them
    // in it, and leaves the rest. One of the wizard has a place of its own.
    let of_wizard = content["data"].as_array().is_some_and(|nodes| {
        nodes.iter().any(|node| {
            node["attributes"]
                .get("openaec::pointcloud::survey")
                .is_some()
        })
    });
    if document.scans.is_empty() && of_wizard {
        return Err("this is a project of Pointcloud to Drawing; open it in that wizard".into());
    }
    let root = ifcx_scans::directory(&path).map_err(|error| error.to_string())?;
    let mut problems = Vec::new();
    for scan in &document.scans {
        let name = &scan.relative;
        match fs::canonicalize(&scan.path) {
            Err(_) => problems.push(format!("{name} is missing")),
            Ok(place) if !place.starts_with(&root) => {
                problems.push(format!("{name} lies outside the folder of the project"));
            }
            Ok(_) => match checksum(&scan.path, &mut checksums) {
                Ok(sum) if sum == scan.sha256 => {}
                Ok(_) => problems.push(format!("{name} is not the file the project was made with")),
                Err(error) => problems.push(format!("{name}: {error}")),
            },
        }
    }
    let mut masks = Masks::new();
    for scan in &document.scans {
        if let Some(deletions) = &scan.deletions {
            match read_mask(folder, deletions) {
                Ok(mask) => {
                    masks.insert(scan.id.clone(), mask);
                }
                Err(error) => problems.push(format!(
                    "the deleted points of {} could not be read ({}): {error}",
                    scan.relative, deletions.file
                )),
            }
        }
    }
    let mut meshes = ReadMeshes::new();
    for scan in &document.scans {
        if let Some(named) = &scan.mesh {
            match read_mesh(folder, named) {
                Ok(mesh) => {
                    let topology = pointcloud_core::mesh_topology(&mesh);
                    meshes.insert(scan.id.clone(), (Arc::new(mesh), topology));
                }
                Err(error) => problems.push(format!(
                    "the mesh of {} could not be read ({}): {error}",
                    scan.relative, named.file
                )),
            }
        }
    }
    let mut colours = Colours::new();
    for scan in &document.scans {
        if let Some(named) = &scan.colours {
            match read_colours(folder, named) {
                Ok(read) => {
                    colours.insert(scan.id.clone(), Arc::new(read));
                }
                Err(error) => problems.push(format!(
                    "the photo colours of {} could not be read ({}): {error}",
                    scan.relative, named.file
                )),
            }
        }
    }
    let mut textures = Textures::new();
    for scan in &document.scans {
        let Some(named) = &scan.texture else {
            continue;
        };
        // A mesh that could not be read is among the problems already.
        let Some((mesh, _)) = meshes.get(&scan.id) else {
            continue;
        };
        match read_texture(folder, named, Arc::clone(mesh)) {
            Ok(read) => {
                textures.insert(scan.id.clone(), Arc::new(read));
            }
            Err(error) => problems.push(format!(
                "the texture of the mesh of {} could not be read ({}): {error}",
                scan.relative, named.file
            )),
        }
    }
    let mut faces = Faces::new();
    for scan in &document.scans {
        if let Some(named) = &scan.faces {
            match read_faces(folder, named) {
                Ok(read) => {
                    faces.insert(scan.id.clone(), read);
                }
                Err(error) => problems.push(format!(
                    "the detected faces of {} could not be read ({}): {error}",
                    scan.relative, named.file
                )),
            }
        }
    }
    if !problems.is_empty() {
        return Err(super::named(problems.iter().map(String::as_str)));
    }
    Ok(Loaded {
        open: opened(path, text, document)?,
        checksums,
        masks,
        meshes,
        colours,
        faces,
        textures,
    })
}

/// Fill in where each scan lies from the folder of the project, and its
/// checksum.
fn refer(
    document: &mut Document,
    project: &Path,
    same_folder: bool,
    checksums: &mut Checksums,
) -> Result<Vec<String>, String> {
    let root = ifcx_scans::directory(project)
        .map_err(|error| format!("{}: {error}", project.display()))?;
    let mut changed = Vec::new();
    for scan in &mut document.scans {
        if !same_folder || scan.relative.is_empty() {
            let place = fs::canonicalize(&scan.path)
                .map_err(|error| format!("{}: {error}", scan.path.display()))?;
            let inside = place.strip_prefix(&root).map_err(|_| {
                format!(
                    "{} lies outside the folder of the project; save the project beside or above its scans",
                    scan.path.display()
                )
            })?;
            let parts = inside
                .iter()
                .map(|part| part.to_str().ok_or("a scan has a name that is not Unicode"))
                .collect::<Result<Vec<_>, _>>()?;
            scan.relative = parts.join("/");
            ifcx_scans::check_relative(&scan.relative).map_err(|error| error.to_string())?;
        }
        let sum = checksum(&scan.path, checksums)
            .map_err(|error| format!("{}: {error}", scan.path.display()))?;
        if !scan.sha256.is_empty() && scan.sha256 != sum {
            changed.push(scan.relative.clone());
        }
        scan.sha256 = sum;
    }
    Ok(changed)
}

/// Definitions another tool may use by now stay in the file.
pub(crate) fn keep_definitions(ours: &mut Value, base: &Value) {
    if let (Some(ours), Some(base)) = (ours["schemas"].as_object_mut(), base["schemas"].as_object())
    {
        for (name, definition) in base {
            ours.entry(name.clone())
                .or_insert_with(|| definition.clone());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteMode {
    Create,
    UpdateOpen,
    Replace,
}

/// Write a file in one step, so that it is never half there.
pub(crate) fn write(path: &Path, text: &str, bom: bool, mode: WriteMode) -> Result<(), String> {
    let result = || -> io::Result<()> {
        let folder = ifcx_scans::directory(path)?;
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Others read a project on a share too; the umask still counts.
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
        let mut file = builder.tempfile_in(folder)?;
        if bom {
            write!(file, "{BOM}")?;
        }
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        match mode {
            WriteMode::Create => {
                file.persist_noclobber(path).map_err(|error| error.error)?;
            }
            WriteMode::UpdateOpen | WriteMode::Replace => {
                // Keep a link to the open file. Save As already resolved its destination.
                let place = if mode == WriteMode::UpdateOpen {
                    fs::canonicalize(path)?
                } else {
                    path.to_owned()
                };
                #[cfg(unix)]
                match fs::symlink_metadata(&place) {
                    Ok(meta) if meta.is_file() => {
                        fs::set_permissions(file.path(), meta.permissions())?
                    }
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => {}
                }
                file.persist(place).map_err(|error| error.error)?;
            }
        }
        Ok(())
    };
    result().map_err(|error| format!("{}: {error}", path.display()))
}

/// The scan work a save writes beside the project.
pub struct Beside {
    pub masks: Masks,
    pub meshes: Meshes,
    pub colours: Colours,
    pub faces: Faces,
    pub textures: Textures,
}

/// Save the project of the window in `path`: into the open project, or as a
/// new file beside its scans. When someone else arranged their window
/// meanwhile, the file keeps theirs: how a window is arranged never keeps
/// the work itself from being saved.
pub fn save(
    path: &Path,
    document: Document,
    section: Option<SectionBox>,
    was: Option<Open>,
    checksums: Checksums,
    work: &Beside,
    overwrite: bool,
) -> Result<Saved, String> {
    let before = was.as_ref().and_then(|was| was.document.workspace.clone());
    let arranged = document.workspace != before;
    let mut plain = document.clone();
    let first = save_all(
        path,
        document,
        section,
        was.clone(),
        checksums.clone(),
        work,
        overwrite,
    );
    match first {
        Err(error) if arranged && was.is_some() && error.contains(document::WORKSPACE) => {
            plain.workspace = before;
            let mut saved = save_all(path, plain, section, was, checksums, work, overwrite)?;
            saved
                .notes
                .push("the window layout that the file has was kept".into());
            Ok(saved)
        }
        answer => answer,
    }
}

fn save_all(
    path: &Path,
    mut document: Document,
    section: Option<SectionBox>,
    was: Option<Open>,
    mut checksums: Checksums,
    work: &Beside,
    overwrite: bool,
) -> Result<Saved, String> {
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    let same = |other: &Path| {
        *other == path
            || matches!((fs::canonicalize(other), fs::canonicalize(&path)), (Ok(a), Ok(b)) if a == b)
    };
    let own = was.as_ref().is_some_and(|was| same(&was.path));
    if !own && !overwrite && path.exists() {
        return Err(format!(
            "{} exists already; open it to change it, or choose another name",
            path.display()
        ));
    }
    let same_folder = was
        .as_ref()
        .is_some_and(|was| was.path.parent() == path.parent());
    let changed = refer(&mut document, &path, same_folder, &mut checksums)?;
    let folder = path.parent().ok_or("the project has no folder")?;
    write_masks(folder, &document, &work.masks)?;
    write_meshes(folder, &document, &work.meshes)?;
    write_colours(folder, &document, &work.colours)?;
    write_faces(folder, &document, &work.faces)?;
    write_textures(folder, &document, &work.textures)?;
    // The files beside a project: the deleted points, the mesh, the photo
    // colours and the detected faces of a scan.
    let files = |document: &Document| -> Vec<String> {
        document
            .scans
            .iter()
            .flat_map(|scan| {
                let deleted = scan.deletions.as_ref().map(|named| named.file.clone());
                let mesh = scan.mesh.as_ref().map(|named| named.file.clone());
                let colours = scan.colours.as_ref().map(|named| named.file.clone());
                let faces = scan.faces.as_ref().map(|named| named.file.clone());
                let texture = scan.texture.as_ref().map(|named| named.file.clone());
                deleted
                    .into_iter()
                    .chain(mesh)
                    .chain(colours)
                    .chain(faces)
                    .chain(texture)
            })
            .collect()
    };
    // Those the project named before and no longer names, once it is saved.
    let named = files(&document);
    let stale: Vec<PathBuf> = was
        .iter()
        .filter(|_| own)
        .flat_map(|was| files(&was.document))
        .filter(|old| !named.contains(old))
        .map(|old| beside(folder, &old))
        .collect();
    let mut notes = Vec::new();
    if !changed.is_empty() {
        notes.push(format!(
            "the new checksum was kept of {}, which changed on disk",
            super::named(changed.iter().map(String::as_str))
        ));
    }

    let copy_mode = if overwrite {
        WriteMode::Replace
    } else {
        WriteMode::Create
    };
    let (text, ours, seen, written) = match &was {
        Some(was) if own => {
            let same = document.write(&was.base["header"], &was.base["imports"])?;
            let mut same_kept = same.clone();
            keep_definitions(&mut same_kept, &was.base);
            if same_kept == was.base {
                return Ok(Saved {
                    open: Open {
                        section,
                        document,
                        ..was.clone()
                    },
                    checksums,
                    notes,
                    written: false,
                });
            }
            let imports = document::with_schema(&was.base["imports"]);
            let mut ours = document.write(&was.base["header"], &imports)?;
            keep_definitions(&mut ours, &was.base);
            let seen = ifcx_save::save(&was.text, &was.base, &ours).map_err(|e| e.to_string())?;
            let others = update(&path, was, &ours)?;
            if others {
                notes.push(
                    "someone else changed this file too; both are saved, open it again to see theirs"
                        .into(),
                );
            }
            (seen.clone(), ours, seen, true)
        }
        // Beside the open project: what others keep in that goes along.
        Some(was) => {
            let imports = document::with_schema(&was.base["imports"]);
            let mut ours = document.write(&was.base["header"], &imports)?;
            keep_definitions(&mut ours, &was.base);
            let text =
                ifcx_save::save_copy(&was.text, &was.base, &ours).map_err(|e| e.to_string())?;
            Document::read(&parse(&text)?, path.parent().unwrap_or(&path))?;
            write(&path, &text, false, copy_mode)?;
            (text.clone(), ours, text, true)
        }
        None => {
            let header =
                document::new_header(&crate::bcf::timestamp(crate::camera_views::now_seconds()));
            let ours = document.write(&header, &document::with_schema(&json!([])))?;
            let empty = json!({"header": {}, "imports": [], "schemas": {}, "data": []});
            let text = ifcx_save::save_copy(&empty.to_string(), &empty, &ours)
                .map_err(|e| e.to_string())?;
            Document::read(&parse(&text)?, path.parent().unwrap_or(&path))?;
            write(&path, &text, false, copy_mode)?;
            (text.clone(), ours, text, true)
        }
    };
    for path in stale {
        // Someone else may still name it: then it stays.
        if !text.contains(
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("\0"),
        ) {
            let _ = fs::remove_file(path);
        }
    }
    let mut open = opened(path, text, document)?;
    open.text = seen;
    open.base = ours;
    open.section = section;
    Ok(Saved {
        open,
        checksums,
        notes,
        written,
    })
}

/// Put the changes onto the file as it is on disk now. Answers whether
/// someone else had changed it.
fn update(path: &Path, was: &Open, ours: &Value) -> Result<bool, String> {
    for _ in 0..TRIES {
        let (current, bom) = read(path)?;
        let text = ifcx_save::save_onto(&current, &was.text, &was.base, ours, &[])
            .map_err(|error| error.to_string())?;
        // Never leave a file that cannot be opened again.
        Document::read(&parse(&text)?, path.parent().unwrap_or(path))?;
        if read(path)?.0 != current {
            continue;
        }
        if text != current {
            write(path, &text, bom, WriteMode::UpdateOpen)?;
        }
        return Ok(current != was.text);
    }
    Err("the file keeps changing; try again".into())
}
