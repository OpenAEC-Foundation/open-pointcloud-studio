//! Reading and writing the file of a project, away from the window: scans
//! can be large and lie on a network share.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{json, Value};

use super::document::{self, Document};
use super::Open;
use crate::camera_views::SectionBox;
use crate::ifcx_scans;

/// How often saving starts again when the file keeps changing meanwhile.
const TRIES: usize = 3;
const BOM: char = '\u{feff}';

/// The checksums worked out this session, each for a file of that length and
/// time of change.
pub type Checksums = HashMap<PathBuf, (u64, Option<SystemTime>, String)>;

#[derive(Debug, Clone)]
pub struct Loaded {
    pub open: Open,
    pub checksums: Checksums,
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
    let document = Document::read(&parse(&text)?, folder)?;
    if document.scans.is_empty() {
        return Err("this IFCX file holds no scans of Open Pointcloud Studio".into());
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
    if !problems.is_empty() {
        return Err(super::named(problems.iter().map(String::as_str)));
    }
    Ok(Loaded {
        open: opened(path, text, document)?,
        checksums,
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

/// Write a file in one step, so that it is never half there.
pub(crate) fn write(path: &Path, text: &str, bom: bool, replace: bool) -> Result<(), String> {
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
        if replace {
            // A link to the file stays a link.
            let place = fs::canonicalize(path)?;
            #[cfg(unix)]
            fs::set_permissions(file.path(), fs::metadata(&place)?.permissions())?;
            file.persist(place).map_err(|error| error.error)?;
        } else {
            file.persist_noclobber(path).map_err(|error| error.error)?;
        }
        Ok(())
    };
    result().map_err(|error| format!("{}: {error}", path.display()))
}

/// Save the project of the window in `path`: into the open project, or as a
/// new file beside its scans.
pub fn save(
    path: &Path,
    mut document: Document,
    section: Option<SectionBox>,
    was: Option<Open>,
    mut checksums: Checksums,
) -> Result<Saved, String> {
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    let same = |other: &Path| {
        *other == path
            || matches!((fs::canonicalize(other), fs::canonicalize(&path)), (Ok(a), Ok(b)) if a == b)
    };
    let own = was.as_ref().is_some_and(|was| same(&was.path));
    if !own && path.exists() {
        return Err(format!(
            "{} exists already; open it to change it, or choose another name",
            path.display()
        ));
    }
    let same_folder = was
        .as_ref()
        .is_some_and(|was| was.path.parent() == path.parent());
    let changed = refer(&mut document, &path, same_folder, &mut checksums)?;
    let mut notes = Vec::new();
    if !changed.is_empty() {
        notes.push(format!(
            "the new checksum was kept of {}, which changed on disk",
            super::named(changed.iter().map(String::as_str))
        ));
    }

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
            write(&path, &text, false, false)?;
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
            write(&path, &text, false, false)?;
            (text.clone(), ours, text, true)
        }
    };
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
            write(path, &text, bom, true)?;
        }
        return Ok(current != was.text);
    }
    Err("the file keeps changing; try again".into())
}
