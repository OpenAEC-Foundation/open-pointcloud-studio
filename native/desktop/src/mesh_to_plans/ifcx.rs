//! The project of Pointcloud to Drawing as an IFCX file: a node for the
//! plan, one for each scan it was made from, one for each level and one for
//! the survey, with the definitions of the shared OpenAEC schema. Lengths are
//! in metres and angles in radians. The points stay in the scan files; the
//! file names each with its checksum.
//!
//! What another program keeps in the file stays there. Saving puts the
//! changes onto the file as it is on disk at that moment, and refuses when
//! someone else changed the same place.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use pointcloud_core::plans::{
    BuildingFrame, Confidence, Level, PlanRegion, SurveyGrid, SurveyStats,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::project::{
    BoxRecord, Datum, MeshToPlansProject, Regions, Settings, SourceRef, StepRecord, SurveyRecord,
    FORMAT, VERSION,
};
use crate::cloud_transform::CloudTransform;
use crate::ifcx_project::document::{
    self, compose, degrees, radians, seconds, time, value, Node, LABEL, SCAN, TRANSFORM,
};
use crate::ifcx_project::file;
use crate::ifcx_scans;

const PLAN: &str = "openaec::pointcloud::plan";
const LEVEL: &str = "openaec::pointcloud::level";
const SURVEY: &str = "openaec::pointcloud::survey";
/// How often saving starts again when the file keeps changing meanwhile.
const TRIES: usize = 3;

/// A file as it was last read or written here: what saving compares with.
#[derive(Clone)]
struct Seen {
    text: String,
    base: Value,
}

static SEEN: LazyLock<Mutex<HashMap<PathBuf, Seen>>> = LazyLock::new(Mutex::default);
/// The length of a scan, its time of change and the checksum it then had.
type ScanDigest = (u64, u64, String);

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, ScanDigest>>> = LazyLock::new(Mutex::default);

fn none<T>(value: &Option<T>) -> bool {
    value.is_none()
}

fn zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScanData {
    path: String,
    sha256: String,
    #[serde(default)]
    byte_length: u64,
    #[serde(default, skip_serializing_if = "none")]
    modified_at: Option<String>,
    #[serde(default)]
    point_count: u64,
    #[serde(default, skip_serializing_if = "zero")]
    deleted_points: u64,
    #[serde(default, skip_serializing_if = "none")]
    deletions_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_classes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrameData {
    rotation: f64,
    #[serde(default, skip_serializing_if = "none")]
    second_direction: Option<f64>,
    origin: [f64; 2],
    peil_z: f64,
}

impl From<BuildingFrame> for FrameData {
    fn from(frame: BuildingFrame) -> Self {
        Self {
            rotation: radians(frame.rotation_deg),
            second_direction: frame.second_direction_deg.map(radians),
            origin: frame.origin,
            peil_z: frame.peil_z,
        }
    }
}

impl From<FrameData> for BuildingFrame {
    fn from(data: FrameData) -> Self {
        Self {
            rotation_deg: degrees(data.rotation),
            second_direction_deg: data.second_direction.map(degrees),
            origin: data.origin,
            peil_z: data.peil_z,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct DatumData {
    #[serde(default, skip_serializing_if = "none")]
    nap_offset: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    north: Option<f64>,
}

#[derive(Serialize, Deserialize)]
struct BoxData {
    min: [f64; 3],
    max: [f64; 3],
    #[serde(default, skip_serializing_if = "none")]
    rotation: Option<f64>,
}

impl From<BoxRecord> for BoxData {
    fn from(record: BoxRecord) -> Self {
        Self {
            min: record.min,
            max: record.max,
            rotation: (record.rotation_deg != 0.0).then(|| radians(record.rotation_deg)),
        }
    }
}

impl From<BoxData> for BoxRecord {
    fn from(data: BoxData) -> Self {
        Self {
            min: data.min,
            max: data.max,
            rotation_deg: data.rotation.map_or(0.0, degrees),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RegionsData {
    #[serde(default, skip_serializing_if = "none")]
    core: Option<BoxData>,
    #[serde(default, skip_serializing_if = "none")]
    building: Option<BoxData>,
    #[serde(default, skip_serializing_if = "none")]
    site: Option<BoxData>,
    #[serde(default, skip_serializing_if = "none")]
    chosen_core: Option<BoxData>,
    #[serde(default, skip_serializing_if = "none")]
    chosen_rotation: Option<f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsData {
    cut_height: f64,
    scale: u32,
    paper: String,
    sure: f32,
    check: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StepData {
    id: String,
    status: String,
    #[serde(default, skip_serializing_if = "none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    basis: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    finished_at: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    duration: Option<f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanData {
    scans: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    frame: Option<FrameData>,
    #[serde(default, skip_serializing_if = "none")]
    datum: Option<DatumData>,
    #[serde(default, skip_serializing_if = "none")]
    regions: Option<RegionsData>,
    #[serde(default, skip_serializing_if = "none")]
    settings: Option<SettingsData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<StepData>,
}

#[derive(Serialize, Deserialize)]
struct PartData {
    criterion: String,
    score: f32,
}

#[derive(Serialize, Deserialize)]
struct ConfidenceData {
    score: f32,
    band: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<PartData>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LevelData {
    plan: String,
    code: String,
    kind: String,
    floor_z: f64,
    #[serde(default, skip_serializing_if = "none")]
    ceiling_z: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    slab_underside_z: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    slab_thickness: Option<f64>,
    cut_height: f64,
    #[serde(default, skip_serializing_if = "none")]
    tilt_mm_per_m: Option<[f64; 2]>,
    share: f64,
    is_peil: bool,
    confidence: ConfidenceData,
    status: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GridData {
    origin: [f64; 3],
    cell_xy: f64,
    cell_z: f64,
    size: [u32; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatsData {
    points_read: u64,
    points: u64,
    occupied_cells: u64,
    noise_cells: u64,
    noise_groups: u64,
    byte_length: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SurveyData {
    plan: String,
    frame: FrameData,
    grid: GridData,
    level_histogram: Vec<u32>,
    footprint: Vec<PlanRegion>,
    footprint_area: f64,
    #[serde(default, skip_serializing_if = "none")]
    ground_z: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    below_z: Option<f64>,
    #[serde(default)]
    below_points: u64,
    #[serde(default)]
    below_clusters: u32,
    stats: StatsData,
    #[serde(default)]
    duration: f64,
}

/// The name of a variant as the schema lists it: in small letters.
fn word(variant: impl Serialize) -> String {
    serde_json::to_value(variant)
        .ok()
        .and_then(|value| value.as_str().map(str::to_lowercase))
        .unwrap_or_default()
}

fn variant<T: DeserializeOwned>(word: &str, place: &str) -> Result<T, String> {
    let mut letters = word.chars();
    let name: String = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    serde_json::from_value(Value::String(name))
        .map_err(|_| format!("{place} has the unknown value {word}"))
}

/// The identifier of a part of a project: the same for the same part each
/// time the project is written.
fn part_id(project: &str, kind: &str, key: &str) -> String {
    let hash = Sha256::digest(format!("{project}/{kind}/{key}"));
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

fn is_relative(name: &str) -> bool {
    ifcx_scans::check_relative(name).is_ok()
}

/// A scan as the file names it: from the folder of the project when it lies
/// in it, and by its whole path otherwise.
fn scan_name(path: &Path, folder: &Path) -> Result<String, String> {
    let unicode = "a scan has a name that is not Unicode";
    if let Ok(inside) = path.strip_prefix(folder) {
        let parts = inside
            .iter()
            .map(|part| part.to_str().ok_or(unicode))
            .collect::<Result<Vec<_>, _>>()?;
        let name = parts.join("/");
        if is_relative(&name) {
            return Ok(name);
        }
    }
    let name = path.to_str().ok_or(unicode)?;
    if is_relative(name) {
        // It would be read as a file in the folder of the project.
        let whole = std::path::absolute(path).map_err(|error| error.to_string())?;
        return whole.to_str().map(str::to_owned).ok_or(unicode.into());
    }
    Ok(name.to_owned())
}

fn scan_path(name: &str, folder: &Path) -> PathBuf {
    if is_relative(name) {
        name.split('/')
            .fold(folder.to_path_buf(), |path, part| path.join(part))
    } else {
        PathBuf::from(name)
    }
}

fn known_digest(source: &SourceRef) -> Option<String> {
    let digests = DIGESTS.lock().unwrap_or_else(PoisonError::into_inner);
    digests
        .get(&source.path)
        .filter(|(length, changed, _)| *length == source.file_len && *changed == source.mtime)
        .map(|(_, _, sum)| sum.clone())
}

fn remember_digest(path: &Path, length: u64, changed: u64, sum: &str) {
    DIGESTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf(), (length, changed, sum.to_owned()));
}

/// The scans whose checksum is not known yet, each with its length.
pub(crate) fn undigested(sources: &[SourceRef]) -> Vec<SourceRef> {
    sources
        .iter()
        .filter(|source| known_digest(source).is_none())
        .cloned()
        .collect()
}

/// Work out the checksum of these scans. One that cannot be read is left
/// for saving to report.
pub(crate) fn digest_all(sources: &[SourceRef]) {
    for source in sources {
        let _ = digest(source);
    }
}

fn digest(source: &SourceRef) -> Result<String, String> {
    if let Some(sum) = known_digest(source) {
        return Ok(sum);
    }
    let sum = ifcx_scans::digest(&source.path)
        .map_err(|error| format!("{}: {error}", source.path.display()))?;
    remember_digest(&source.path, source.file_len, source.mtime, &sum);
    Ok(sum)
}

/// What this application writes of a project, and nothing else.
fn written(
    project: &MeshToPlansProject,
    folder: &Path,
    header: &Value,
    imports: &Value,
) -> Result<Value, String> {
    let plan = &project.id;
    let mut children = Map::new();
    let mut nodes = Vec::new();
    let mut scans = Vec::new();
    for (place, source) in project.sources.iter().enumerate() {
        let name = scan_name(&source.path, folder)?;
        let id = part_id(plan, "scan", &name);
        let deleted = source.deleted_points > 0;
        let mut attributes = json!({(SCAN): value(ScanData {
            path: name,
            sha256: digest(source)?,
            byte_length: source.file_len,
            modified_at: time(source.mtime),
            point_count: source.points,
            deleted_points: source.deleted_points,
            deletions_digest: deleted.then(|| source.deletions_digest.clone()),
            hidden_classes: source.hidden_classes.clone(),
        })});
        let transform = CloudTransform {
            scale: source.scale,
            offset: source.offset,
        };
        if !transform.is_identity() {
            let CloudTransform { scale, offset } = transform;
            attributes[TRANSFORM] = json!({"transform": [
                [scale[0], 0.0, 0.0, 0.0],
                [0.0, scale[1], 0.0, 0.0],
                [0.0, 0.0, scale[2], 0.0],
                [offset[0], offset[1], offset[2], 1.0],
            ]});
        }
        children.insert(format!("scan-{place:03}"), id.clone().into());
        nodes.push(json!({"path": id, "attributes": attributes}));
        scans.push(id);
    }
    for (place, level) in project.levels.iter().enumerate() {
        let id = part_id(plan, "level", &level.id);
        let data = LevelData {
            plan: plan.clone(),
            code: level.id.clone(),
            kind: word(level.kind),
            floor_z: level.floor_z,
            ceiling_z: level.ceiling_z,
            slab_underside_z: level.slab_underside,
            slab_thickness: level.slab_thickness,
            cut_height: level.cut_height,
            tilt_mm_per_m: level.tilt_mm_per_m,
            share: level.share,
            is_peil: level.is_peil,
            confidence: ConfidenceData {
                score: level.confidence.score,
                band: word(level.confidence.band),
                parts: level
                    .confidence
                    .parts
                    .iter()
                    .map(|(criterion, score)| PartData {
                        criterion: word(criterion),
                        score: *score,
                    })
                    .collect(),
            },
            status: word(level.status),
        };
        children.insert(format!("level-{place:03}"), id.clone().into());
        nodes.push(json!({
            "path": id,
            "attributes": {(LABEL): level.name, (LEVEL): value(data)},
        }));
    }
    if let Some(survey) = &project.survey {
        let id = part_id(plan, "survey", "");
        let data = SurveyData {
            plan: plan.clone(),
            frame: survey.frame.into(),
            grid: GridData {
                origin: survey.grid.origin,
                cell_xy: survey.grid.cell_xy,
                cell_z: survey.grid.cell_z,
                size: survey.grid.size,
            },
            level_histogram: survey.level_histogram.clone(),
            footprint: survey.footprint.clone(),
            footprint_area: survey.footprint_area,
            ground_z: survey.ground_z,
            below_z: survey.below_z,
            below_points: survey.below_points,
            below_clusters: survey.below_clusters,
            stats: StatsData {
                points_read: survey.stats.points_read,
                points: survey.stats.points,
                occupied_cells: survey.stats.occupied_cells,
                noise_cells: survey.stats.noise_cells,
                noise_groups: survey.stats.noise_groups,
                byte_length: survey.stats.bytes,
            },
            duration: survey.seconds,
        };
        children.insert("survey".into(), id.clone().into());
        nodes.push(json!({"path": id, "attributes": {(SURVEY): value(data)}}));
    }
    let regions = project.regions;
    let data = PlanData {
        scans,
        frame: project.frame.map(FrameData::from),
        datum: Some(DatumData {
            nap_offset: project.datum.nap_offset,
            north: project.datum.north_deg.map(radians),
        }),
        regions: Some(RegionsData {
            core: regions.core.map(BoxData::from),
            building: regions.building.map(BoxData::from),
            site: regions.site.map(BoxData::from),
            chosen_core: regions.chosen_core.map(BoxData::from),
            chosen_rotation: regions.chosen_rotation.map(radians),
        }),
        settings: Some(SettingsData {
            cut_height: project.settings.cut_height_default,
            scale: project.settings.plan_scale,
            paper: project.settings.paper.clone(),
            sure: project.settings.sure,
            check: project.settings.check,
        }),
        steps: project
            .steps
            .iter()
            .map(|(id, step)| StepData {
                id: id.clone(),
                status: step.status.clone(),
                reason: step.reason.clone(),
                basis: step.basis.clone(),
                finished_at: step.finished.and_then(time),
                duration: step.seconds,
            })
            .collect(),
    };
    let mut root = json!({
        "path": plan,
        "attributes": {(LABEL): project.name, (PLAN): value(data)},
    });
    if !children.is_empty() {
        root["children"] = children.into();
    }
    nodes.insert(0, root);
    document::file(header, imports, nodes)
}

fn child<'a>(nodes: &'a [Node], path: &str, what: &str) -> Result<&'a Node, String> {
    nodes
        .iter()
        .find(|node| node.path == path)
        .ok_or_else(|| format!("{what} {path} is missing"))
}

/// The project in a file in `folder`. What another program wrote is left
/// alone; what this application wrote and cannot read is an error, so that
/// saving never replaces it.
fn project_of(file: &Value, folder: &Path) -> Result<MeshToPlansProject, String> {
    if file["header"]["ifcxVersion"] != "ifcx_alpha" {
        return Err(format!(
            "unsupported IFCX version {}",
            file["header"]["ifcxVersion"]
        ));
    }
    let nodes = compose(file["data"].as_array().ok_or("data is not a list")?)?;
    let mut plans = nodes
        .iter()
        .filter(|node| node.attributes.contains_key(PLAN));
    let root = plans
        .next()
        .ok_or("the file is no Pointcloud to Drawing project")?;
    if plans.next().is_some() {
        return Err("the file holds more than one Pointcloud to Drawing project".into());
    }
    let plan: PlanData = root.get(PLAN)?.ok_or("the project has no plan")?;
    let created = seconds(
        file["header"]["timestamp"]
            .as_str()
            .map(str::to_owned)
            .as_ref(),
    );
    let mut project = MeshToPlansProject {
        format: FORMAT.into(),
        version: VERSION,
        id: root.path.clone(),
        name: root
            .attributes
            .get(LABEL)
            .and_then(Value::as_str)
            .unwrap_or("Project")
            .to_owned(),
        created,
        modified: created,
        sources: Vec::new(),
        frame: plan.frame.map(BuildingFrame::from),
        datum: plan.datum.map_or_else(Datum::default, |datum| Datum {
            nap_offset: datum.nap_offset,
            north_deg: datum.north.map(degrees),
        }),
        regions: plan
            .regions
            .map_or_else(Regions::default, |regions| Regions {
                core: regions.core.map(BoxRecord::from),
                building: regions.building.map(BoxRecord::from),
                site: regions.site.map(BoxRecord::from),
                chosen_core: regions.chosen_core.map(BoxRecord::from),
                chosen_rotation: regions.chosen_rotation.map(degrees),
            }),
        settings: plan
            .settings
            .map_or_else(Settings::default, |settings| Settings {
                cut_height_default: settings.cut_height,
                plan_scale: settings.scale,
                paper: settings.paper,
                sure: settings.sure,
                check: settings.check,
            }),
        steps: plan
            .steps
            .into_iter()
            .map(|step| {
                let record = StepRecord {
                    status: step.status,
                    reason: step.reason,
                    basis: step.basis,
                    finished: step
                        .finished_at
                        .as_ref()
                        .map(|moment| seconds(Some(moment))),
                    seconds: step.duration,
                };
                (step.id, record)
            })
            .collect::<BTreeMap<_, _>>(),
        survey: None,
        levels: Vec::new(),
    };
    for id in &plan.scans {
        let node = child(&nodes, id, "scan")?;
        let data: ScanData = node
            .get(SCAN)?
            .ok_or_else(|| format!("scan {id} has no file"))?;
        let transform = match node.attributes.get(TRANSFORM) {
            None => CloudTransform::default(),
            Some(value) => serde_json::from_value::<[[f64; 4]; 4]>(value["transform"].clone())
                .ok()
                .and_then(document::placement)
                .ok_or_else(|| {
                    format!(
                        "scan {} is turned in the file; this version only moves and scales scans",
                        data.path
                    )
                })?,
        };
        let path = scan_path(&data.path, folder);
        let changed = seconds(data.modified_at.as_ref());
        remember_digest(&path, data.byte_length, changed, &data.sha256);
        project.sources.push(SourceRef {
            path,
            file_len: data.byte_length,
            mtime: changed,
            points: data.point_count,
            scale: transform.scale,
            offset: transform.offset,
            deleted_points: data.deleted_points,
            deletions_digest: data
                .deletions_digest
                .unwrap_or_else(|| format!("{:016x}", 0)),
            hidden_classes: data.hidden_classes,
        });
    }
    for (slot, path) in &root.children {
        if slot.starts_with("level-") {
            let node = child(&nodes, path, "level")?;
            let data: LevelData = node
                .get(LEVEL)?
                .ok_or_else(|| format!("level {path} has no heights"))?;
            let place = format!("level {}", data.code);
            project.levels.push(Level {
                id: data.code,
                name: node.label("Level"),
                kind: variant(&data.kind, &place)?,
                floor_z: data.floor_z,
                ceiling_z: data.ceiling_z,
                slab_underside: data.slab_underside_z,
                slab_thickness: data.slab_thickness,
                cut_height: data.cut_height,
                tilt_mm_per_m: data.tilt_mm_per_m,
                share: data.share,
                is_peil: data.is_peil,
                confidence: Confidence {
                    score: data.confidence.score,
                    parts: data
                        .confidence
                        .parts
                        .iter()
                        .map(|part| Ok((variant(&part.criterion, &place)?, part.score)))
                        .collect::<Result<_, String>>()?,
                    band: variant(&data.confidence.band, &place)?,
                },
                status: variant(&data.status, &place)?,
            });
        } else if slot == "survey" {
            let data: SurveyData = child(&nodes, path, "survey")?
                .get(SURVEY)?
                .ok_or("the survey has no values")?;
            project.survey = Some(SurveyRecord {
                grid: SurveyGrid {
                    origin: data.grid.origin,
                    cell_xy: data.grid.cell_xy,
                    cell_z: data.grid.cell_z,
                    size: data.grid.size,
                },
                frame: data.frame.into(),
                level_histogram: data.level_histogram,
                footprint: data.footprint,
                footprint_area: data.footprint_area,
                ground_z: data.ground_z,
                below_z: data.below_z,
                below_points: data.below_points,
                below_clusters: data.below_clusters,
                stats: SurveyStats {
                    points_read: data.stats.points_read,
                    points: data.stats.points,
                    occupied_cells: data.stats.occupied_cells,
                    noise_cells: data.stats.noise_cells,
                    noise_groups: data.stats.noise_groups,
                    bytes: data.stats.byte_length,
                },
                seconds: data.duration,
            });
        }
    }
    Ok(project)
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn read(path: &Path) -> Result<(MeshToPlansProject, Seen), String> {
    let (text, _) = file::read(path)?;
    let value = file::parse(&text)?;
    let folder = folder_of(path);
    let project = project_of(&value, folder)?;
    let mut base = written(&project, folder, &value["header"], &value["imports"])?;
    file::keep_definitions(&mut base, &value);
    Ok((project, Seen { text, base }))
}

/// Read a project without keeping it as the one to save onto.
pub(crate) fn peek(path: &Path) -> Result<MeshToPlansProject, String> {
    read(path).map(|(project, _)| project)
}

/// Read a project to work on.
pub(crate) fn load(path: &Path) -> Result<MeshToPlansProject, String> {
    let (project, seen) = read(path)?;
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf(), seen);
    Ok(project)
}

/// Write the project to its file. What changed since the file was last read
/// or written here goes onto the file as it is on disk now.
pub(crate) fn save(path: &Path, project: &MeshToPlansProject) -> Result<(), String> {
    let folder = folder_of(path);
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut was = SEEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(path)
        .cloned();
    if was.is_none() && path.exists() {
        was = Some(read(path)?.1);
    }
    let seen = match was {
        Some(was) => {
            let mut ours = written(project, folder, &was.base["header"], &was.base["imports"])?;
            file::keep_definitions(&mut ours, &was.base);
            if ours == was.base && path.exists() {
                return Ok(());
            }
            let text =
                ifcx_save::save(&was.text, &was.base, &ours).map_err(|error| error.to_string())?;
            if path.exists() {
                update(path, &was, &ours)?;
            } else {
                file::write(path, &text, false, file::WriteMode::Create)?;
            }
            Seen { text, base: ours }
        }
        None => {
            let header = json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "ifcxVersion": "ifcx_alpha",
                "dataVersion": "1.0.0",
                "author": "Open Pointcloud Studio",
                "timestamp": crate::bcf::timestamp(project.created),
            });
            let ours = written(project, folder, &header, &document::with_schema(&json!([])))?;
            let empty = json!({"header": {}, "imports": [], "schemas": {}, "data": []});
            let text = ifcx_save::save_copy(&empty.to_string(), &empty, &ours)
                .map_err(|error| error.to_string())?;
            project_of(&file::parse(&text)?, folder)?;
            file::write(path, &text, false, file::WriteMode::Create)?;
            Seen { text, base: ours }
        }
    };
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf(), seen);
    Ok(())
}

/// Put the changes onto the file as it is on disk now.
fn update(path: &Path, was: &Seen, ours: &Value) -> Result<(), String> {
    for _ in 0..TRIES {
        let (current, bom) = file::read(path)?;
        let text = ifcx_save::save_onto(&current, &was.text, &was.base, ours, &[])
            .map_err(|error| error.to_string())?;
        // Never leave a file that cannot be opened again.
        project_of(&file::parse(&text)?, folder_of(path))?;
        if file::read(path)?.0 != current {
            continue;
        }
        if text != current {
            file::write(path, &text, bom, file::WriteMode::UpdateOpen)?;
        }
        return Ok(());
    }
    Err("the file keeps changing; try again".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointcloud_core::plans::{Criterion, LevelKind, LevelStatus};
    use std::time::UNIX_EPOCH;

    fn source(path: &Path) -> SourceRef {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "0 0 0\n1 1 1\n").unwrap();
        let metadata = fs::metadata(path).unwrap();
        SourceRef {
            path: path.to_path_buf(),
            file_len: metadata.len(),
            mtime: metadata
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            points: 2,
            scale: [1.0; 3],
            offset: [0.0; 3],
            deleted_points: 0,
            deletions_digest: format!("{:016x}", 0),
            hidden_classes: vec![7, 18],
        }
    }

    fn level(id: &str, kind: LevelKind, floor_z: f64) -> Level {
        Level {
            id: id.into(),
            name: format!("Level {id}"),
            kind,
            floor_z,
            ceiling_z: Some(floor_z + 2.95),
            slab_underside: None,
            slab_thickness: Some(0.25),
            cut_height: 1.2,
            tilt_mm_per_m: Some([0.1, -0.2]),
            share: 0.8,
            is_peil: floor_z == 0.0,
            confidence: Confidence::of(vec![(Criterion::Sharpness, 0.9), (Criterion::Area, 0.8)]),
            status: if floor_z == 0.0 {
                LevelStatus::Edited
            } else {
                LevelStatus::Found
            },
        }
    }

    /// A project with everything the wizard keeps: a scan in its folder and
    /// one elsewhere that was moved and has deleted points.
    fn sample(folder: &Path, elsewhere: &Path) -> MeshToPlansProject {
        let mut project = MeshToPlansProject::new("Office");
        project.created = 1_798_000_000;
        project.modified = project.created;
        project
            .sources
            .push(source(&folder.join("scans").join("hall.xyz")));
        let mut moved = source(&elsewhere.join("site.xyz"));
        moved.scale = [1.0, 1.0, 2.0];
        moved.offset = [155_000.25, 463_000.5, -1.75];
        moved.deleted_points = 1;
        moved.deletions_digest = "00000000000000ab".into();
        moved.hidden_classes.clear();
        project.sources.push(moved);
        project.frame = Some(BuildingFrame {
            second_direction_deg: Some(107.5),
            peil_z: 0.125,
            ..BuildingFrame::new(17.25, [0.5, 3.0])
        });
        project.datum = Datum {
            nap_offset: Some(1.85),
            north_deg: Some(12.5),
        };
        let core = BoxRecord {
            min: [-12.0, -9.0, -1.3],
            max: [32.0, 28.0, 10.8],
            rotation_deg: 17.25,
        };
        project.regions = Regions {
            core: Some(core),
            building: Some(BoxRecord {
                rotation_deg: 0.0,
                ..core
            }),
            site: None,
            chosen_core: Some(core),
            chosen_rotation: Some(17.0),
        };
        project.settings.paper = "A2".into();
        project.steps.insert(
            "prepare".into(),
            StepRecord {
                status: "confirmed".into(),
                reason: None,
                basis: Some("0123456789abcdef0123456789abcdef".into()),
                finished: Some(1_798_000_100),
                seconds: Some(11.25),
            },
        );
        project.steps.insert(
            "mesh".into(),
            StepRecord {
                status: "failed".into(),
                reason: Some("out of memory".into()),
                basis: None,
                finished: None,
                seconds: None,
            },
        );
        project.survey = Some(SurveyRecord {
            grid: SurveyGrid {
                origin: [-30.0, -20.0, -1.3],
                cell_xy: 0.05,
                cell_z: 0.02,
                size: [4, 3, 5],
            },
            frame: BuildingFrame::new(17.25, [0.5, 3.0]),
            level_histogram: vec![0, 12, 3, 0, 9],
            footprint: vec![PlanRegion {
                outer: vec![[0.0, 0.0], [24.0, 0.0], [24.0, 14.0], [0.0, 0.0]],
                holes: vec![vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 1.0]]],
            }],
            footprint_area: 336.0,
            ground_z: Some(-0.16),
            below_z: Some(-2.0),
            below_points: 3652,
            below_clusters: 3,
            stats: SurveyStats {
                points_read: 2,
                points: 2,
                occupied_cells: 2,
                noise_cells: 1,
                noise_groups: 1,
                bytes: 60,
            },
            seconds: 11.125,
        });
        project.levels = vec![
            level("00", LevelKind::Ground, 0.0),
            level("01", LevelKind::Storey, 3.2),
            level("R", LevelKind::Roof, 9.6),
        ];
        project
    }

    /// The file as another program leaves it after `change`.
    fn as_another_program(file: &Path, change: impl FnOnce(&mut Value)) {
        let mut value: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        change(&mut value);
        fs::write(file, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    }

    fn plan_of(value: &mut Value) -> &mut Value {
        value["data"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|node| node["attributes"].get(PLAN).is_some())
            .unwrap()
    }

    #[test]
    fn a_project_with_everything_comes_back_and_saving_it_again_changes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("Office");
        let file = folder.join("project.ifcx");
        let project = sample(&folder, &directory.path().join("elsewhere"));
        save(&file, &project).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        // The scan in the folder is named from it and has its checksum.
        let scans: Vec<&Value> = value["data"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|node| node["attributes"].get(SCAN))
            .collect();
        assert_eq!(scans.len(), 2);
        assert_eq!(scans[0]["path"], "scans/hall.xyz");
        assert_eq!(
            scans[0]["sha256"],
            ifcx_scans::digest(&project.sources[0].path).unwrap()
        );
        // Each part is a node of its own, with the definition it follows.
        for name in [PLAN, LEVEL, SURVEY, SCAN] {
            assert!(value["schemas"].get(name).is_some(), "{name}");
        }
        assert_eq!(peek(&file).unwrap(), project);
        assert_eq!(load(&file).unwrap(), project);
        save(&file, &project).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        // A process that never read the file writes nothing either.
        SEEN.lock().unwrap().remove(&file);
        save(&file, &project).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn what_another_program_keeps_in_the_file_stays_there() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("Office");
        let file = folder.join("project.ifcx");
        let mut project = sample(&folder, &directory.path().join("elsewhere"));
        save(&file, &project).unwrap();
        as_another_program(&file, |value| {
            value["header"]["vendor"] = json!("kept");
            value["data"].as_array_mut().unwrap().push(json!({
                "path": "a-wall-of-another-program",
                "attributes": {"vendor::wall": {"height": 0.300_000_000_000_000_04_f64}},
            }));
            let plan = plan_of(value);
            plan["attributes"]["vendor::remark"] = json!("checked on site");
            plan["attributes"][PLAN]["ofALaterVersion"] = json!([1, 2, 3]);
        });
        let unchanged = fs::read_to_string(&file).unwrap();
        // Opening and saving without a change leaves every byte.
        assert_eq!(load(&file).unwrap(), project);
        save(&file, &project).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), unchanged);
        // After a change only that changed.
        project.datum.north_deg = Some(24.0);
        project.levels.remove(1);
        save(&file, &project).unwrap();
        let mut value: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(value["header"]["vendor"], "kept");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("0.30000000000000004"), "{text}");
        let plan = plan_of(&mut value);
        assert_eq!(plan["attributes"]["vendor::remark"], "checked on site");
        assert_eq!(
            plan["attributes"][PLAN]["ofALaterVersion"],
            json!([1, 2, 3])
        );
        assert_eq!(load(&file).unwrap(), project);
    }

    #[test]
    fn a_change_someone_else_saved_meanwhile_is_kept_and_the_same_place_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("Office");
        let file = folder.join("project.ifcx");
        let mut project = sample(&folder, &directory.path().join("elsewhere"));
        save(&file, &project).unwrap();
        // A colleague renames the project and adds a node while it is open here.
        as_another_program(&file, |value| {
            plan_of(value)["attributes"][LABEL] = json!("Office, north wing");
            value["data"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path": "their-note", "attributes": {"vendor::note": "theirs"}}));
        });
        project.datum.nap_offset = Some(2.1);
        save(&file, &project).unwrap();
        let both = load(&file).unwrap();
        assert_eq!(both.name, "Office, north wing");
        assert_eq!(both.datum.nap_offset, Some(2.1));
        assert!(fs::read_to_string(&file).unwrap().contains("their-note"));

        // Both change the height of P: nothing is written.
        let mut project = both;
        as_another_program(&file, |value| {
            plan_of(value)["attributes"][PLAN]["datum"]["napOffset"] = json!(3.0);
        });
        let theirs = fs::read_to_string(&file).unwrap();
        project.datum.nap_offset = Some(4.0);
        let refused = save(&file, &project).unwrap_err();
        assert!(refused.contains(PLAN), "{refused}");
        assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    }

    #[test]
    fn a_file_without_a_plan_or_with_values_of_another_kind_is_no_project() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("project.ifcx");
        let project = sample(directory.path(), &directory.path().join("elsewhere"));
        save(&file, &project).unwrap();
        let good = fs::read_to_string(&file).unwrap();
        as_another_program(&file, |value| {
            plan_of(value)["attributes"]
                .as_object_mut()
                .unwrap()
                .remove(PLAN);
        });
        assert_eq!(
            peek(&file).unwrap_err(),
            "the file is no Pointcloud to Drawing project"
        );
        fs::write(&file, &good).unwrap();
        as_another_program(&file, |value| {
            for node in value["data"].as_array_mut().unwrap() {
                if let Some(level) = node["attributes"].get_mut(LEVEL) {
                    level["kind"] = json!("attic");
                }
            }
        });
        assert!(peek(&file).unwrap_err().contains("unknown value attic"));
        // A scan that is gone cannot get a checksum; one seen before keeps it.
        fs::write(&file, &good).unwrap();
        let mut project = load(&file).unwrap();
        fs::remove_file(&project.sources[1].path).unwrap();
        project.datum.north_deg = Some(1.0);
        save(&file, &project).unwrap();
        project.sources[1].file_len += 1;
        assert!(save(&file, &project).is_err());
    }
}
