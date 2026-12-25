//! Portable external scan references. Creating a manifest never replaces an existing
//! project. Listing its sources is read-only, including for fields owned by other tools.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

pub(crate) const NODE: &str = "open-pointcloud-studio-scans";
const SCAN: &str = "openaec::pointcloud::scan";

#[derive(Serialize, Deserialize)]
struct Scan {
    path: String,
    sha256: String,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn directory(project: &Path) -> io::Result<PathBuf> {
    let parent = project.parent().unwrap_or(Path::new(""));
    fs::canonicalize(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    })
}

pub(crate) fn digest(file: &Path) -> io::Result<String> {
    if !file.is_file() || !super::project_open::is_scan_file(file) {
        return Err(invalid(format!("Expected a scan file: {}", file.display())));
    }
    let mut hash = Sha256::new();
    io::copy(&mut File::open(file)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn check_relative(name: &str) -> io::Result<()> {
    if name.contains(['\\', ':']) || name.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return Err(invalid(format!(
            "Expected a portable project-relative scan path: {name}"
        )));
    }
    Ok(())
}

pub fn create(project: &Path, inputs: &[PathBuf], timestamp: &str) -> io::Result<()> {
    if !project
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("ifcx"))
        || inputs.is_empty()
    {
        return Err(invalid(
            "Expected an .ifcx output and at least one source scan",
        ));
    }
    let root = directory(project)?;
    let mut nodes = Vec::new();
    let mut children = BTreeMap::new();
    let mut seen = HashSet::new();
    for input in inputs {
        let file = fs::canonicalize(input)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", input.display())))?;
        let relative = file.strip_prefix(&root).map_err(|_| {
            invalid(format!(
                "Scan outside the project directory: {}",
                input.display()
            ))
        })?;
        if seen.insert(file.clone()) {
            let parts = relative
                .iter()
                .map(|s| {
                    s.to_str()
                        .ok_or_else(|| invalid("Scan path is not valid UTF-8"))
                })
                .collect::<io::Result<Vec<_>>>()?;
            let path = parts.join("/");
            check_relative(&path)?;
            let id = uuid::Uuid::new_v4().to_string();
            let scan = Scan {
                path,
                sha256: digest(&file)?,
            };
            // Slot names preserve selection order independently of node order.
            children.insert(format!("scan-{:016x}", nodes.len()), id.clone());
            nodes.push(json!({"path": id, "attributes": {(SCAN): scan}}));
        }
    }
    nodes.insert(0, json!({"path": NODE, "children": children}));
    let document = json!({
        "header": {"id": uuid::Uuid::new_v4().to_string(), "ifcxVersion": "ifcx_alpha", "dataVersion": "1.0.0",
                   "author": "Open Pointcloud Studio", "timestamp": timestamp},
        "imports": [],
        "schemas": {(SCAN): {"value": {"dataType": "Object"}}},
        "data": nodes
    });
    // There is no previously opened document when creating a scan manifest.
    let empty = json!({"header": {}, "imports": [], "schemas": {}, "data": []});
    let text = ifcx_save::save_copy(&empty.to_string(), &empty, &document)
        .map_err(|error| invalid(error.to_string()))?;
    let mut temp = tempfile::NamedTempFile::new_in(&root)?;
    writeln!(temp, "{text}")?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(project)?;
    Ok(())
}

#[derive(Deserialize)]
struct Document {
    header: Header,
    data: Vec<Node>,
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "ifcxVersion")]
    version: String,
}

#[derive(Deserialize)]
struct Node {
    path: String,
    #[serde(default)]
    attributes: Attributes,
    #[serde(default)]
    children: BTreeMap<String, Option<String>>,
}

#[derive(Default, Deserialize)]
struct Attributes {
    #[serde(
        default,
        rename = "openaec::pointcloud::scan",
        deserialize_with = "present"
    )]
    scan: Option<Box<RawValue>>,
    #[serde(
        default,
        rename = "openaec::pointcloud::sources",
        deserialize_with = "present"
    )]
    legacy: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct Sources {
    files: Vec<Scan>,
}

// Keep an explicitly cleared attribute (JSON null) distinct from an absent
// attribute, which inherits the previous declaration for the same node path.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(d).map(Some)
}

fn scan_references(nodes: Vec<Node>) -> io::Result<Vec<Scan>> {
    let mut slots = BTreeMap::new();
    let mut scans = HashMap::new();
    let mut legacy = None;
    for node in nodes {
        if node.path == NODE {
            if node.attributes.legacy.is_some() {
                legacy = node.attributes.legacy;
            }
            slots.extend(node.children.into_iter().filter(|(name, _)| {
                name.strip_prefix("scan-").is_some_and(|index| {
                    index.len() == 16 && index.bytes().all(|b| b.is_ascii_hexdigit())
                })
            }));
        }
        if let Some(scan) = node.attributes.scan {
            scans.insert(node.path, scan);
        }
    }
    if let Some(raw) = legacy.filter(|raw| raw.get() != "null") {
        if slots.values().any(Option::is_some) {
            return Err(invalid(
                "IFCX project contains both inline and linked scan lists",
            ));
        }
        return Ok(serde_json::from_str::<Sources>(raw.get())?.files);
    }
    if slots.is_empty() {
        return Err(invalid(
            "No Open Pointcloud Studio scan references in this IFCX file",
        ));
    }
    slots
        .into_values()
        .flatten()
        .map(|path| {
            let raw = scans
                .get(&path)
                .ok_or_else(|| invalid(format!("Missing IFCX scan node: {path}")))?;
            serde_json::from_str(raw.get())
                .map_err(|e| invalid(format!("Invalid IFCX scan node {path}: {e}")))
        })
        .collect()
}

pub fn verified_files(project: &Path) -> io::Result<Vec<PathBuf>> {
    let root = directory(project)?;
    let mut reader = BufReader::new(File::open(project)?);
    let bom = b"\xEF\xBB\xBF";
    if reader.fill_buf()?.starts_with(bom) {
        reader.consume(bom.len());
    }
    let doc: Document = serde_json::from_reader(reader)?;
    if doc.header.version != "ifcx_alpha" {
        return Err(invalid(format!(
            "Unsupported IFCX version: {}",
            doc.header.version
        )));
    }
    let mut paths = Vec::new();
    for scan in scan_references(doc.data)? {
        check_relative(&scan.path)?;
        let file = fs::canonicalize(root.join(&scan.path))
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", scan.path)))?;
        if !file.starts_with(&root) {
            return Err(invalid(format!(
                "Scan outside the project directory: {}",
                scan.path
            )));
        }
        if digest(&file)? != scan.sha256 {
            return Err(invalid(format!("SHA-256 mismatch for {}", scan.path)));
        }
        paths.push(file);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_open;

    #[test]
    fn references_survive_moving_the_directory_and_leave_the_project_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let original = temp.path().join("original");
        fs::create_dir_all(original.join("scans")).unwrap();
        let input = original.join("scans/café.xyz");
        fs::write(&input, b"0 1 2\n").unwrap();
        let project = original.join("survey.ifcx");
        create(&project, &[input.clone(), input], "2026-12-22T00:00:00Z").unwrap();
        let written = fs::read_to_string(&project).unwrap();
        let document: serde_json::Value = serde_json::from_str(&written).unwrap();
        assert_eq!(document["header"]["timestamp"], "2026-12-22T00:00:00Z");
        assert_eq!(document["imports"], json!([]));
        assert_eq!(document["schemas"][SCAN]["value"]["dataType"], "Object");
        let text = written.replacen(
            "\"imports\":",
            "\"otherVendor\":0.1234567890123456789012345, \"imports\":",
            1,
        );
        assert_ne!(written, text);
        assert!(text.contains("scans/café.xyz"));
        assert!(!text.contains(&*original.to_string_lossy()));
        fs::write(&project, &text).unwrap();
        let moved = temp.path().join("moved");
        fs::rename(original, &moved).unwrap();
        let project = moved.join("survey.ifcx");
        let listed = project_open::list(std::slice::from_ref(&project));
        assert!(listed.errors.is_empty(), "{:?}", listed.errors);
        assert_eq!(
            listed.files,
            [fs::canonicalize(moved.join("scans/café.xyz")).unwrap()]
        );
        assert_eq!(fs::read_to_string(project).unwrap(), text);
    }

    #[test]
    fn lists_the_original_inline_format() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("source.xyz");
        fs::write(&file, b"0 1 2\n").unwrap();
        let manifest = folder.path().join("legacy.ifcx");
        let text = json!({
            "header": {"ifcxVersion": "ifcx_alpha"},
            "data": [{"path": NODE, "attributes": {"openaec::pointcloud::sources": {
                "files": [{"path": "source.xyz", "sha256": digest(&file).unwrap()}]
            }}}]
        })
        .to_string();
        fs::write(&manifest, &text).unwrap();
        assert_eq!(
            verified_files(&manifest).unwrap(),
            [fs::canonicalize(file).unwrap()]
        );
        assert_eq!(fs::read_to_string(manifest).unwrap(), text);
    }

    #[test]
    fn resolves_composed_scan_links_in_selection_order() {
        let mut data = vec![
            json!({"path":"B", "attributes":{(SCAN):{"path":"b.xyz", "sha256":"two"}}}),
            json!({"path":NODE, "children":{"scan-0000000000000001":"B","other-tool":"notes"}}),
            json!({"path":"A", "attributes":{(SCAN):{"path":"original.xyz", "sha256":"one"}}}),
            json!({"path":NODE, "children":{"scan-0000000000000000":"A"}}),
            json!({"path":"A", "attributes":{(SCAN):{"path":"moved.xyz", "sha256":"one"}}}),
        ];
        let read = |data: &[serde_json::Value]| {
            let nodes = serde_json::from_slice(&serde_json::to_vec(data).unwrap()).unwrap();
            scan_references(nodes)
                .map(|scans| scans.into_iter().map(|scan| scan.path).collect::<Vec<_>>())
        };
        assert_eq!(read(&data).unwrap(), ["moved.xyz", "b.xyz"]);
        data.push(json!({"path":"B", "attributes":{(SCAN):null}}));
        assert!(read(&data).unwrap_err().to_string().contains("scan node B"));
        data.push(json!({"path":NODE, "children":{"scan-0000000000000001":null}}));
        assert_eq!(read(&data).unwrap(), ["moved.xyz"]);
        data.push(json!({"path":NODE, "children":{"scan-0000000000000000":"missing"}}));
        assert!(read(&data)
            .unwrap_err()
            .to_string()
            .contains("scan node: missing"));
    }

    #[test]
    fn listing_preserves_the_utf8_signature_and_crlf_line_endings() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("survey.ifcx");
        let scan = temp.path().join("station.xyz");
        fs::write(&scan, b"0 1 2\n").unwrap();
        create(
            &project,
            std::slice::from_ref(&scan),
            "2026-12-22T00:00:00Z",
        )
        .unwrap();
        let original = fs::read_to_string(&project).unwrap();
        let marked = format!("\u{feff}{}", original.replace('\n', "\r\n"));
        fs::write(&project, &marked).unwrap();

        assert_eq!(
            verified_files(&project).unwrap(),
            [fs::canonicalize(scan).unwrap()]
        );
        assert_eq!(fs::read(project).unwrap(), marked.as_bytes());
    }

    #[test]
    fn refuses_changed_or_missing_sources_and_never_replaces_a_project() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("one.xyz");
        let second = temp.path().join("two.pts");
        fs::write(&first, b"1 2 3\n").unwrap();
        fs::write(&second, b"4 5 6\n").unwrap();
        let project = temp.path().join("survey.ifcx");
        create(
            &project,
            &[first.clone(), second.clone()],
            "2026-12-22T00:00:00Z",
        )
        .unwrap();
        let before = fs::read(&project).unwrap();
        assert!(create(&project, &[first], "later").is_err());
        assert_eq!(fs::read(&project).unwrap(), before);
        fs::write(&second, b"4 5 7\n").unwrap();
        let listed = project_open::list(std::slice::from_ref(&project));
        assert!(listed.files.is_empty());
        assert!(listed.errors[0].contains("SHA-256 mismatch for two.pts"));
        fs::remove_file(second).unwrap();
        assert!(verified_files(&project)
            .unwrap_err()
            .to_string()
            .contains("two.pts"));
        assert_eq!(fs::read(project).unwrap(), before);
    }

    #[test]
    fn rejects_nonportable_references_and_documents_without_a_scan_manifest() {
        for name in ["../other.xyz", "/tmp/cloud.xyz", "C:/cloud.xyz", "x\\y.xyz"] {
            assert!(check_relative(name).is_err(), "{name}");
        }
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("other.ifcx");
        for doc in ["{}", r#"{"header":{"ifcxVersion":"ifcx_alpha"},"data":[]}"#] {
            fs::write(&project, doc).unwrap();
            assert!(verified_files(&project).is_err());
        }
    }
}
