//! What a project holds, and how that lies in an IFCX file: a node for each
//! scan, saved view, drawing and sheet, named by its identifier, under one
//! node of the application. The definitions are those of the shared OpenAEC
//! schema: lengths in metres, angles in radians, and a size on the paper or
//! in pixels with its unit in its name.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use pointcloud_core::StraightLineOptions;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::camera_views::{self, Annotation, SavedView, SectionBox, ViewFrame, WalkCamera};
use crate::cloud_transform::CloudTransform;
use crate::drawing_notes::DrawingNote;
use crate::ifcx_scans::NODE as ROOT;
use crate::layouts::{Layout, Paper, PaperNote, PlacedKind, Viewport};
use crate::measure::{MeasureMode, Measurement};
use crate::saved_drawings::{DrawingBox, SavedDrawing, StoredRequest};
use crate::selection::ClassVisibility;
use crate::sheet_dialog::SheetKind;
use crate::ColorMode;

use super::workspace::WorkspaceData;

/// The release of the shared schema that files name in `imports`.
pub const SCHEMA_VERSION: &str = "2026.52.1";
/// Where the releases of the shared schema are.
const SCHEMA_RELEASES: &str =
    "https://github.com/OpenAEC-Foundation/ifcx-schema/releases/download/";
/// The definitions of this application, as `parts/open-pointcloud-studio.ifcx`
/// of the shared schema has them. That release does not hold them yet, so a
/// file carries those it uses.
const DEFINITIONS: &str = include_str!("../../../assets/ifcx/open-pointcloud-studio.ifcx");

pub(crate) const LABEL: &str = "openaec::label";
pub(crate) const TRANSFORM: &str = "usd::xformop";
const VISIBILITY: &str = "usd::usdgeom::visibility";
pub(crate) const SCAN: &str = "openaec::pointcloud::scan";
const VIEW: &str = "openaec::pointcloud::view";
const DRAWING: &str = "openaec::pointcloud::drawing";
const SHEET: &str = "openaec::pointcloud::sheet";
const SECTION: &str = "openaec::pointcloud::section";
const MEASUREMENT: &str = "openaec::pointcloud::measurement";
pub(super) const WORKSPACE: &str = "openaec::pointcloud::workspace";

/// A scan of the project. Its points stay in its own file.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    /// The path of its node.
    pub id: String,
    /// Its place among the scans.
    pub slot: u64,
    /// Where its file is on this computer.
    pub path: PathBuf,
    /// Where its file is from the folder of the project, with "/".
    pub relative: String,
    pub sha256: String,
    pub transform: CloudTransform,
    pub visible: bool,
    /// The points that were deleted from it, when there are any.
    pub deletions: Option<Deletions>,
    /// The mesh that was made of it, when there is one.
    pub mesh: Option<MeshFile>,
    /// The colours its points were given from photos, when there are any.
    pub colours: Option<ColourFile>,
    /// The faces that were detected in it, when there are any.
    pub faces: Option<FaceFile>,
    /// The photo texture of its mesh, when the mesh has one.
    pub texture: Option<TextureFile>,
}

/// The photo texture of the mesh that was made of a scan. It is in a file of
/// its own beside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureFile {
    /// The pages of the texture.
    pub pages: u64,
    /// The SHA-256 of the file.
    pub sha256: String,
    /// Where the file is from the folder of the project, with "/".
    pub file: String,
    /// Whether the texture is shown.
    pub visible: bool,
}

impl TextureFile {
    /// That of a texture with this checksum, in the file its scan and its
    /// content name.
    pub fn of(scan: &str, pages: u64, sha256: &str, visible: bool) -> Self {
        let name: String = scan
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        Self {
            pages,
            file: format!("{name}-{}.texture", &sha256[..sha256.len().min(16)]),
            sha256: sha256.to_owned(),
            visible,
        }
    }
}

/// The faces that were detected in a scan. They are in a file of their own
/// beside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceFile {
    /// The faces and the cylinders together.
    pub count: u64,
    /// The SHA-256 of the file.
    pub sha256: String,
    /// Where the file is from the folder of the project, with "/".
    pub file: String,
    /// Whether the faces are shown.
    pub visible: bool,
}

impl FaceFile {
    /// That of faces with this checksum, in the file their scan and their
    /// content name.
    pub fn of(scan: &str, count: u64, sha256: &str, visible: bool) -> Self {
        let name: String = scan
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        Self {
            count,
            file: format!("{name}-{}.faces", &sha256[..sha256.len().min(16)]),
            sha256: sha256.to_owned(),
            visible,
        }
    }
}

/// The colours the points of a scan were given from photos. They are in a
/// file of their own beside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColourFile {
    /// The points that have a colour.
    pub points: u64,
    /// The SHA-256 of the file.
    pub sha256: String,
    /// Where the file is from the folder of the project, with "/".
    pub file: String,
}

impl ColourFile {
    /// That of colours with this checksum, in the file their scan and their
    /// content name.
    pub fn of(scan: &str, points: u64, sha256: &str) -> Self {
        let name: String = scan
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        Self {
            points,
            file: format!("{name}-{}.colours", &sha256[..sha256.len().min(16)]),
            sha256: sha256.to_owned(),
        }
    }
}

/// The mesh that was made of a scan. It is in a file of its own beside the
/// project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshFile {
    pub triangles: u64,
    /// The SHA-256 of the file.
    pub sha256: String,
    /// Where the file is from the folder of the project, with "/".
    pub file: String,
    /// Whether the mesh is shown.
    pub visible: bool,
}

impl MeshFile {
    /// That of a mesh with this checksum, in the file its scan and its
    /// content name.
    pub fn of(scan: &str, triangles: u64, sha256: &str, visible: bool) -> Self {
        let name: String = scan
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        Self {
            triangles,
            file: format!("{name}-{}.mesh", &sha256[..sha256.len().min(16)]),
            sha256: sha256.to_owned(),
            visible,
        }
    }
}

/// Which points of a scan are deleted. The mask is in a file of its own
/// beside the project: it has a bit for every point of the scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deletions {
    pub points: u64,
    /// `DeletionMask::digest` of the mask, in sixteen hexadecimal digits.
    pub digest: String,
    /// Where the mask is from the folder of the project, with "/".
    pub file: String,
}

impl Deletions {
    /// Those of a mask, in the file its scan and its content name.
    pub fn of(scan: &str, mask: &crate::selection::DeletionMask) -> Self {
        let digest = format!("{:016x}", mask.digest());
        let name: String = scan
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        Self {
            points: mask.count,
            file: format!("{name}-{digest}.deleted"),
            digest,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    pub scans: Vec<Scan>,
    pub classes: ClassVisibility,
    pub views: Vec<SavedView>,
    pub drawings: Vec<SavedDrawing>,
    pub sheets: Vec<Layout>,
    pub section: Option<SectionBox>,
    pub measurement: Option<Measurement>,
    /// The tabs of the window, how it is split and where each tab looks.
    pub workspace: Option<WorkspaceData>,
}

fn none<T>(value: &Option<T>) -> bool {
    value.is_none()
}

/// Degrees as radians. The tenth decimal of a degree is far below what a
/// scan can show, and rounding there lets the same turn come back.
pub(crate) fn radians(degrees: f64) -> f64 {
    round(degrees).to_radians()
}

pub(crate) fn degrees(radians: f64) -> f64 {
    round(radians.to_degrees())
}

fn round(degrees: f64) -> f64 {
    (degrees * 1e10).round() / 1e10
}

fn flag(value: bool) -> Option<bool> {
    value.then_some(true)
}

pub(crate) fn time(seconds: u64) -> Option<String> {
    (seconds > 0).then(|| crate::bcf::timestamp(seconds))
}

/// The seconds since 1970 of a moment in UTC as this application writes it;
/// zero, as for a view of before times were kept, for another notation.
pub(crate) fn seconds(value: Option<&String>) -> u64 {
    let Some(value) = value else { return 0 };
    let part = |from: usize, to: usize| value.get(from..to).and_then(|part| part.parse().ok());
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        part(0, 4),
        part(5, 7),
        part(8, 10),
        part(11, 13),
        part(14, 16),
        part(17, 19),
    ) else {
        return 0;
    };
    let shifted: u64 = if month > 2 { month - 3 } else { month + 9 };
    let year: u64 = if month > 2 { year } else { year.max(1) - 1 };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * shifted + 2) / 5 + day;
    let found = days.saturating_sub(719_469) * 86_400 + hour * 3_600 + minute * 60 + second;
    if crate::bcf::timestamp(found) == *value {
        found
    } else {
        0
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScanData {
    path: String,
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deleted_points: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deletions_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deletions_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_triangles: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mesh_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    coloured_points: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colours_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colours_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    faces: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    faces_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    faces_path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    faces_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_texture_pages: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_texture_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh_texture_path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mesh_texture_hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_classes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoxData {
    min: [f64; 3],
    max: [f64; 3],
    #[serde(default, skip_serializing_if = "none")]
    rotation: Option<f64>,
}

impl BoxData {
    fn new(min: [f64; 3], max: [f64; 3], rotation: f64) -> Self {
        Self {
            min,
            max,
            rotation: (rotation != 0.0).then(|| radians(rotation)),
        }
    }

    fn rotation(&self) -> f64 {
        self.rotation.map_or(0.0, degrees)
    }
}

#[derive(Serialize, Deserialize)]
struct SectionData {
    enabled: bool,
    #[serde(flatten)]
    shape: BoxData,
}

impl From<SectionBox> for SectionData {
    fn from(section: SectionBox) -> Self {
        Self {
            enabled: section.enabled,
            shape: BoxData::new(section.min, section.max, section.rotation),
        }
    }
}

impl From<SectionData> for SectionBox {
    fn from(data: SectionData) -> Self {
        Self {
            enabled: data.enabled,
            min: data.shape.min,
            max: data.shape.max,
            rotation: data.shape.rotation(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct MeasurementData {
    mode: String,
    points: Vec<[f64; 3]>,
    finished: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CameraData {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan_px: [f32; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WalkData {
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
    field_of_view: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrameData {
    scene_min: [f64; 3],
    scene_max: [f64; 3],
    viewport_px: [f32; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum RemarkData {
    Note {
        id: String,
        point: [f64; 3],
        text: String,
        #[serde(default, skip_serializing_if = "none")]
        created_at: Option<String>,
    },
    Line {
        from: [f64; 3],
        to: [f64; 3],
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewData {
    scan: String,
    camera: CameraData,
    #[serde(default, skip_serializing_if = "none")]
    walk: Option<WalkData>,
    #[serde(default, skip_serializing_if = "none")]
    frame: Option<FrameData>,
    #[serde(default, skip_serializing_if = "none")]
    section: Option<SectionData>,
    #[serde(default, skip_serializing_if = "none")]
    color_mode: Option<ColorMode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<RemarkData>,
    #[serde(default, skip_serializing_if = "none")]
    created_at: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    locked: Option<bool>,
}

impl ViewData {
    fn of(view: &SavedView, scan: &str) -> Self {
        Self {
            scan: scan.to_owned(),
            camera: CameraData {
                yaw: view.yaw,
                pitch: view.pitch,
                zoom: view.zoom,
                pan_px: view.pan,
            },
            walk: view.walk.map(|walk| WalkData {
                eye: walk.eye,
                yaw: walk.yaw,
                pitch: walk.pitch,
                field_of_view: walk.field_of_view,
            }),
            frame: view.frame.map(|frame| FrameData {
                scene_min: frame.scene_min,
                scene_max: frame.scene_max,
                viewport_px: frame.viewport,
            }),
            section: view.section.map(SectionData::from),
            color_mode: view.color_mode,
            annotations: view
                .annotations
                .iter()
                .map(|annotation| match annotation {
                    Annotation::Note {
                        point,
                        text,
                        guid,
                        created,
                    } => RemarkData::Note {
                        id: guid.clone(),
                        point: *point,
                        text: text.clone(),
                        created_at: time(*created),
                    },
                    Annotation::Line { from, to } => RemarkData::Line {
                        from: *from,
                        to: *to,
                    },
                })
                .collect(),
            created_at: time(view.created),
            locked: flag(view.locked),
        }
    }

    fn view(self, guid: &str, name: String, source: PathBuf) -> SavedView {
        SavedView {
            source,
            name,
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            zoom: self.camera.zoom,
            pan: self.camera.pan_px,
            guid: guid.to_owned(),
            created: seconds(self.created_at.as_ref()),
            walk: self.walk.map(|walk| WalkCamera {
                eye: walk.eye,
                yaw: walk.yaw,
                pitch: walk.pitch,
                field_of_view: walk.field_of_view,
            }),
            frame: self.frame.map(|frame| ViewFrame {
                scene_min: frame.scene_min,
                scene_max: frame.scene_max,
                viewport: frame.viewport_px,
            }),
            section: self.section.map(SectionBox::from),
            color_mode: self.color_mode,
            annotations: self
                .annotations
                .into_iter()
                .map(|remark| match remark {
                    RemarkData::Note {
                        id,
                        point,
                        text,
                        created_at,
                    } => Annotation::Note {
                        point,
                        text,
                        guid: id,
                        created: seconds(created_at.as_ref()),
                    },
                    RemarkData::Line { from, to } => Annotation::Line { from, to },
                })
                .collect(),
            // The file holds no image of the view.
            snapshot_due: true,
            locked: self.locked.unwrap_or(false),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinesData {
    tolerance: f64,
    min_length: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsData {
    points: bool,
    fill: bool,
    grid: f64,
    min_wall_thickness: f64,
    max_wall_thickness: f64,
    square: bool,
    #[serde(default, skip_serializing_if = "none")]
    straight_lines: Option<LinesData>,
    units: String,
    origin: String,
    point_spacing: f64,
    max_points: usize,
    #[serde(default, skip_serializing_if = "none")]
    sample_percent: Option<f64>,
    point_layers: String,
    color: String,
    version: String,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum NoteData {
    Text {
        id: String,
        at: [f64; 3],
        height_mm: f64,
        text: String,
    },
    Dimension {
        id: String,
        from: [f64; 3],
        to: [f64; 3],
        offset: f64,
        height_mm: f64,
        #[serde(default, skip_serializing_if = "none")]
        text: Option<String>,
    },
    Leader {
        id: String,
        from: [f64; 3],
        to: [f64; 3],
        height_mm: f64,
        text: String,
    },
    Line {
        id: String,
        from: [f64; 3],
        to: [f64; 3],
    },
}

impl From<&DrawingNote> for NoteData {
    fn from(note: &DrawingNote) -> Self {
        match note.clone() {
            DrawingNote::Text {
                id,
                at,
                height,
                value,
            } => Self::Text {
                id,
                at,
                height_mm: height,
                text: value,
            },
            DrawingNote::Dimension {
                id,
                from,
                to,
                offset,
                height,
                text,
            } => Self::Dimension {
                id,
                from,
                to,
                offset,
                height_mm: height,
                text,
            },
            DrawingNote::Leader {
                id,
                from,
                to,
                height,
                value,
            } => Self::Leader {
                id,
                from,
                to,
                height_mm: height,
                text: value,
            },
            DrawingNote::Line { id, from, to } => Self::Line { id, from, to },
        }
    }
}

impl From<NoteData> for DrawingNote {
    fn from(data: NoteData) -> Self {
        match data {
            NoteData::Text {
                id,
                at,
                height_mm,
                text,
            } => Self::Text {
                id,
                at,
                height: height_mm,
                value: text,
            },
            NoteData::Dimension {
                id,
                from,
                to,
                offset,
                height_mm,
                text,
            } => Self::Dimension {
                id,
                from,
                to,
                offset,
                height: height_mm,
                text,
            },
            NoteData::Leader {
                id,
                from,
                to,
                height_mm,
                text,
            } => Self::Leader {
                id,
                from,
                to,
                height: height_mm,
                value: text,
            },
            NoteData::Line { id, from, to } => Self::Line { id, from, to },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DrawingData {
    kind: SheetKind,
    scans: Vec<String>,
    #[serde(rename = "box")]
    shape: BoxData,
    view: String,
    #[serde(default, skip_serializing_if = "none")]
    thickness: Option<f64>,
    settings: SettingsData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<NoteData>,
    #[serde(default, skip_serializing_if = "none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    created_at: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    locked: Option<bool>,
}

impl DrawingData {
    fn of(drawing: &SavedDrawing, scans: Vec<String>) -> Self {
        let request = &drawing.request;
        Self {
            kind: drawing.kind,
            scans,
            shape: BoxData::new(
                drawing.section.min,
                drawing.section.max,
                drawing.section.rotation,
            ),
            view: drawing.view.clone(),
            thickness: drawing.thickness,
            settings: SettingsData {
                points: request.points,
                fill: request.fill,
                grid: request.grid,
                min_wall_thickness: request.min_wall_thickness,
                max_wall_thickness: request.max_wall_thickness,
                square: request.square,
                straight_lines: request.straight_lines.map(|lines| LinesData {
                    tolerance: lines.tolerance,
                    min_length: lines.min_length,
                }),
                units: request.units.clone(),
                origin: request.origin.clone(),
                point_spacing: request.point_spacing,
                max_points: request.max_points,
                sample_percent: Some(request.sample_percent),
                point_layers: request.point_layers.clone(),
                color: request.color.clone(),
                version: request.version.clone(),
            },
            annotations: drawing.annotations.iter().map(NoteData::from).collect(),
            scale: drawing.scale,
            created_at: time(drawing.created),
            locked: flag(drawing.locked),
        }
    }

    fn drawing(self, guid: &str, name: String, sources: Vec<PathBuf>) -> SavedDrawing {
        let settings = self.settings;
        SavedDrawing {
            guid: guid.to_owned(),
            name,
            kind: self.kind,
            section: DrawingBox {
                min: self.shape.min,
                max: self.shape.max,
                rotation: self.shape.rotation(),
            },
            view: self.view,
            thickness: self.thickness,
            request: StoredRequest {
                points: settings.points,
                fill: settings.fill,
                grid: settings.grid,
                max_wall_thickness: settings.max_wall_thickness,
                min_wall_thickness: settings.min_wall_thickness,
                square: settings.square,
                straight_lines: settings.straight_lines.map(|lines| StraightLineOptions {
                    tolerance: lines.tolerance,
                    min_length: lines.min_length,
                }),
                units: settings.units,
                origin: settings.origin,
                point_spacing: settings.point_spacing,
                max_points: settings.max_points,
                sample_percent: settings.sample_percent.unwrap_or(100.0),
                point_layers: settings.point_layers,
                color: settings.color,
                version: settings.version,
            },
            sources,
            created: seconds(self.created_at.as_ref()),
            locked: self.locked.unwrap_or(false),
            annotations: self
                .annotations
                .into_iter()
                .map(DrawingNote::from)
                .collect(),
            scale: self.scale,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewportData {
    id: String,
    kind: PlacedKind,
    target: String,
    centre_mm: [f64; 2],
    size_mm: [f64; 2],
    #[serde(default, skip_serializing_if = "none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "none")]
    locked: Option<bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum PaperNoteData {
    Text {
        id: String,
        at_mm: [f64; 2],
        height_mm: f64,
        text: String,
    },
    Line {
        id: String,
        from_mm: [f64; 2],
        to_mm: [f64; 2],
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetData {
    number: String,
    paper: Paper,
    landscape: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    project: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    drawn_by: String,
    viewports: Vec<ViewportData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<PaperNoteData>,
    #[serde(default, skip_serializing_if = "none")]
    created_at: Option<String>,
}

impl SheetData {
    fn of(sheet: &Layout) -> Self {
        Self {
            number: sheet.number.clone(),
            paper: sheet.paper,
            landscape: sheet.landscape,
            project: sheet.project.clone(),
            date: sheet.date.clone(),
            drawn_by: sheet.drawn_by.clone(),
            viewports: sheet
                .viewports
                .iter()
                .map(|viewport| ViewportData {
                    id: viewport.id.clone(),
                    kind: viewport.kind,
                    target: viewport.guid.clone(),
                    centre_mm: viewport.centre,
                    size_mm: viewport.size,
                    scale: Some(viewport.scale),
                    title: viewport.title.clone(),
                    name: viewport.name.clone(),
                    locked: flag(viewport.locked),
                })
                .collect(),
            notes: sheet
                .notes
                .iter()
                .map(|note| match note.clone() {
                    PaperNote::Text {
                        id,
                        at,
                        height,
                        value,
                    } => PaperNoteData::Text {
                        id,
                        at_mm: at,
                        height_mm: height,
                        text: value,
                    },
                    PaperNote::Line { id, from, to } => PaperNoteData::Line {
                        id,
                        from_mm: from,
                        to_mm: to,
                    },
                })
                .collect(),
            created_at: time(sheet.created),
        }
    }

    fn sheet(self, guid: &str, name: String) -> Layout {
        Layout {
            guid: guid.to_owned(),
            number: self.number,
            name,
            paper: self.paper,
            landscape: self.landscape,
            project: self.project,
            date: self.date,
            drawn_by: self.drawn_by,
            viewports: self
                .viewports
                .into_iter()
                .map(|viewport| Viewport {
                    id: viewport.id,
                    kind: viewport.kind,
                    guid: viewport.target,
                    centre: viewport.centre_mm,
                    size: viewport.size_mm,
                    scale: viewport
                        .scale
                        .unwrap_or(crate::layouts::model::DEFAULT_SCALE),
                    title: viewport.title,
                    name: viewport.name,
                    locked: viewport.locked.unwrap_or(false),
                })
                .collect(),
            notes: self
                .notes
                .into_iter()
                .map(|note| match note {
                    PaperNoteData::Text {
                        id,
                        at_mm,
                        height_mm,
                        text,
                    } => PaperNote::Text {
                        id,
                        at: at_mm,
                        height: height_mm,
                        value: text,
                    },
                    PaperNoteData::Line { id, from_mm, to_mm } => PaperNote::Line {
                        id,
                        from: from_mm,
                        to: to_mm,
                    },
                })
                .collect(),
            created: seconds(self.created_at.as_ref()),
        }
    }
}

/// A value of the application as the file has it. All of them can be written.
pub(crate) fn value(data: impl Serialize) -> Value {
    serde_json::to_value(data).unwrap_or_default()
}

/// The identifier of a scan by the name the views know its file by.
type Sources = HashMap<PathBuf, String>;

fn view_attributes(view: &SavedView, sources: &Sources) -> Option<Value> {
    let scan = sources.get(&view.source)?;
    Some(json!({(LABEL): view.name, (VIEW): value(ViewData::of(view, scan))}))
}

fn drawing_attributes(drawing: &SavedDrawing, sources: &Sources) -> Option<Value> {
    let scans = drawing
        .sources
        .iter()
        .map(|source| sources.get(source).cloned())
        .collect::<Option<Vec<_>>>()?;
    Some(json!({(LABEL): drawing.name, (DRAWING): value(DrawingData::of(drawing, scans))}))
}

fn sheet_attributes(sheet: &Layout) -> Value {
    json!({(LABEL): sheet.name, (SHEET): value(SheetData::of(sheet))})
}

fn scan_attributes(scan: &Scan, classes: ClassVisibility) -> Value {
    let mut attributes = json!({(SCAN): value(ScanData {
        path: scan.relative.clone(),
        sha256: scan.sha256.clone(),
        deleted_points: scan.deletions.as_ref().map(|deletions| deletions.points),
        deletions_digest: scan.deletions.as_ref().map(|deletions| deletions.digest.clone()),
        deletions_path: scan.deletions.as_ref().map(|deletions| deletions.file.clone()),
        mesh_triangles: scan.mesh.as_ref().map(|mesh| mesh.triangles),
        mesh_sha256: scan.mesh.as_ref().map(|mesh| mesh.sha256.clone()),
        mesh_path: scan.mesh.as_ref().map(|mesh| mesh.file.clone()),
        mesh_hidden: scan.mesh.as_ref().is_some_and(|mesh| !mesh.visible),
        coloured_points: scan.colours.as_ref().map(|colours| colours.points),
        colours_sha256: scan.colours.as_ref().map(|colours| colours.sha256.clone()),
        colours_path: scan.colours.as_ref().map(|colours| colours.file.clone()),
        faces: scan.faces.as_ref().map(|faces| faces.count),
        faces_sha256: scan.faces.as_ref().map(|faces| faces.sha256.clone()),
        faces_path: scan.faces.as_ref().map(|faces| faces.file.clone()),
        faces_hidden: scan.faces.as_ref().is_some_and(|faces| !faces.visible),
        mesh_texture_pages: scan.texture.as_ref().map(|texture| texture.pages),
        mesh_texture_sha256: scan.texture.as_ref().map(|texture| texture.sha256.clone()),
        mesh_texture_path: scan.texture.as_ref().map(|texture| texture.file.clone()),
        mesh_texture_hidden: scan
            .texture
            .as_ref()
            .is_some_and(|texture| !texture.visible),
        hidden_classes: classes.hidden_codes().collect(),
    })});
    if !scan.transform.is_identity() {
        let CloudTransform { scale, offset } = scan.transform;
        attributes[TRANSFORM] = json!({"transform": [
            [scale[0], 0.0, 0.0, 0.0],
            [0.0, scale[1], 0.0, 0.0],
            [0.0, 0.0, scale[2], 0.0],
            [offset[0], offset[1], offset[2], 1.0],
        ]});
    }
    if !scan.visible {
        attributes[VISIBILITY] = json!({"visibility": "invisible"});
    }
    attributes
}

/// Everything of a view but the scan it is of, to see whether it changed.
pub fn view_print(view: &SavedView) -> String {
    json!([view.name, ViewData::of(view, "")]).to_string()
}

pub fn drawing_print(drawing: &SavedDrawing) -> String {
    json!([drawing.name, DrawingData::of(drawing, Vec::new())]).to_string()
}

pub fn sheet_print(sheet: &Layout) -> String {
    json!([sheet.name, SheetData::of(sheet)]).to_string()
}

impl Document {
    /// What the project holds of each view, drawing and sheet.
    pub fn prints(&self) -> BTreeMap<String, String> {
        let views = self.views.iter().map(|view| (&view.guid, view_print(view)));
        let drawings = self
            .drawings
            .iter()
            .map(|drawing| (&drawing.guid, drawing_print(drawing)));
        let sheets = self
            .sheets
            .iter()
            .map(|sheet| (&sheet.guid, sheet_print(sheet)));
        views
            .chain(drawings)
            .chain(sheets)
            .map(|(guid, print)| (guid.clone(), print))
            .collect()
    }

    fn sources(&self) -> Sources {
        self.scans
            .iter()
            .map(|scan| (camera_views::source_key(&scan.path), scan.id.clone()))
            .collect()
    }

    /// What this application writes of the project, and nothing else.
    pub fn write(&self, header: &Value, imports: &Value) -> Result<Value, String> {
        let sources = self.sources();
        let mut children = Map::new();
        let mut nodes = Vec::new();
        let mut add = |slot: String, path: &str, attributes: Value| {
            children.insert(slot, path.into());
            nodes.push(json!({"path": path, "attributes": attributes}));
        };
        for scan in &self.scans {
            add(
                format!("scan-{:016x}", scan.slot),
                &scan.id,
                scan_attributes(scan, self.classes),
            );
        }
        for view in &self.views {
            let attributes = view_attributes(view, &sources)
                .ok_or_else(|| format!("the scan of view {} is not in the project", view.name))?;
            add(format!("view-{}", view.guid), &view.guid, attributes);
        }
        for drawing in &self.drawings {
            let attributes = drawing_attributes(drawing, &sources).ok_or_else(|| {
                format!("a scan of drawing {} is not in the project", drawing.name)
            })?;
            add(
                format!("drawing-{}", drawing.guid),
                &drawing.guid,
                attributes,
            );
        }
        for sheet in &self.sheets {
            add(
                format!("sheet-{}", sheet.guid),
                &sheet.guid,
                sheet_attributes(sheet),
            );
        }
        let mut own = Map::new();
        if let Some(section) = self.section {
            own.insert(SECTION.into(), value(SectionData::from(section)));
        }
        if let Some(measurement) = &self.measurement {
            own.insert(
                MEASUREMENT.into(),
                value(MeasurementData {
                    mode: measurement.mode.key().into(),
                    points: measurement.points.clone(),
                    finished: measurement.finished,
                }),
            );
        }
        if let Some(workspace) = &self.workspace {
            own.insert(WORKSPACE.into(), value(workspace));
        }
        if !children.is_empty() || !own.is_empty() {
            let mut root = json!({"path": ROOT, "children": children});
            if !own.is_empty() {
                root["attributes"] = own.into();
            }
            nodes.insert(0, root);
        }
        file(header, imports, nodes)
    }

    /// The project in the text of a file in `folder`. What another tool
    /// wrote is left alone; what this application wrote and cannot read is an
    /// error, so that saving never replaces it.
    pub fn read(file: &Value, folder: &Path) -> Result<Self, String> {
        if file["header"]["ifcxVersion"] != "ifcx_alpha" {
            return Err(format!(
                "unsupported IFCX version {}",
                file["header"]["ifcxVersion"]
            ));
        }
        let nodes = compose(file["data"].as_array().ok_or("data is not a list")?)?;
        let mut document = Self::default();
        let root = nodes.iter().find(|node| node.path == ROOT);
        if let Some(root) = root {
            if root.attributes.contains_key("openaec::pointcloud::sources") {
                return Err("this list of scans was made by a trial version; make it again".into());
            }
            document.section = root
                .get::<SectionData>(SECTION)?
                .map(SectionBox::from)
                .map(|section| {
                    section
                        .valid()
                        .then_some(section)
                        .ok_or("the section box cannot be used")
                })
                .transpose()?;
            document.measurement = root
                .get::<MeasurementData>(MEASUREMENT)?
                .map(|data| {
                    Ok::<_, String>(Measurement {
                        mode: MeasureMode::from_key(&data.mode)
                            .ok_or_else(|| format!("unknown measurement {}", data.mode))?,
                        points: data.points,
                        finished: data.finished,
                    })
                })
                .transpose()?;
            document.workspace = root.get::<WorkspaceData>(WORKSPACE)?;
            if let Some(workspace) = &document.workspace {
                workspace.check()?;
            }
            for (slot, path) in &root.children {
                let Some(slot) = slot
                    .strip_prefix("scan-")
                    .filter(|slot| slot.len() == 16)
                    .and_then(|slot| u64::from_str_radix(slot, 16).ok())
                else {
                    continue;
                };
                let node = nodes
                    .iter()
                    .find(|node| node.path == *path)
                    .ok_or_else(|| format!("scan {path} is missing"))?;
                let (scan, classes) = node.scan(slot, folder)?;
                if !document.scans.is_empty() && document.classes != classes {
                    return Err(format!(
                        "{} has a different classification filter; Studio uses one filter for all scans",
                        scan.relative
                    ));
                }
                document.classes = classes;
                document.scans.push(scan);
            }
        }
        let places: HashMap<&str, PathBuf> = document
            .scans
            .iter()
            .map(|scan| (scan.id.as_str(), camera_views::source_key(&scan.path)))
            .collect();
        let place = |node: &Node, scan: &str| {
            places
                .get(scan)
                .cloned()
                .ok_or_else(|| format!("{} uses scan {scan}, which is missing", node.path))
        };
        let (mut views, mut drawings, mut sheets) = (Vec::new(), Vec::new(), Vec::new());
        for node in &nodes {
            let unusable = || format!("{} has values this version cannot use", node.path);
            if let Some(data) = node.get::<ViewData>(VIEW)? {
                let source = place(node, &data.scan)?;
                let view = data.view(&node.path, node.label("View"), source);
                views.push(view.intact().then_some(view).ok_or_else(unusable)?);
            }
            if let Some(data) = node.get::<DrawingData>(DRAWING)? {
                let sources = data
                    .scans
                    .iter()
                    .map(|scan| place(node, scan))
                    .collect::<Result<_, _>>()?;
                let drawing = data.drawing(&node.path, node.label("Drawing"), sources);
                drawings.push(drawing.intact().then_some(drawing).ok_or_else(unusable)?);
            }
            if let Some(data) = node.get::<SheetData>(SHEET)? {
                let sheet = data.sheet(&node.path, node.label("Sheet"));
                sheets.push(sheet.intact().then_some(sheet).ok_or_else(unusable)?);
            }
        }
        document.views = views;
        document.drawings = drawings;
        document.sheets = sheets;
        Ok(document)
    }
}

/// A file of these nodes, with the definitions of this application that
/// they use.
pub(crate) fn file(header: &Value, imports: &Value, nodes: Vec<Value>) -> Result<Value, String> {
    let definitions: Value =
        serde_json::from_str(DEFINITIONS).map_err(|error| error.to_string())?;
    let used: Map<String, Value> = definitions["schemas"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| {
            nodes
                .iter()
                .any(|node| node["attributes"].get(name.as_str()).is_some())
        })
        .map(|(name, definition)| (name.clone(), definition.clone()))
        .collect();
    Ok(json!({"header": header, "imports": imports, "schemas": used, "data": nodes}))
}

/// A new file: its header and the shared schema it follows.
pub fn new_header(timestamp: &str) -> Value {
    json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "ifcxVersion": "ifcx_alpha",
        "dataVersion": "1.0.0",
        "author": "Open Pointcloud Studio",
        "timestamp": timestamp,
    })
}

/// The imports with the shared schema among them.
pub fn with_schema(imports: &Value) -> Value {
    let mut imports = imports.as_array().cloned().unwrap_or_default();
    if schema_version(&Value::Array(imports.clone())).is_none() {
        imports.push(json!({"uri": format!("{SCHEMA_RELEASES}v{SCHEMA_VERSION}/openaec.ifcx")}));
    }
    imports.into()
}

/// The release of the shared schema that a file names.
pub fn schema_version(imports: &Value) -> Option<String> {
    imports.as_array()?.iter().find_map(|import| {
        let rest = import["uri"].as_str()?.strip_prefix(SCHEMA_RELEASES)?;
        Some(rest.split('/').next()?.trim_start_matches('v').to_owned())
    })
}

/// A node as IFCX puts it together from every place that names its path: the
/// last value of a name counts, and null takes it away.
pub(crate) struct Node {
    pub(crate) path: String,
    pub(crate) attributes: Map<String, Value>,
    pub(crate) children: BTreeMap<String, String>,
}

impl Node {
    pub(crate) fn get<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        self.attributes
            .get(name)
            .map(|value| {
                serde_json::from_value(value.clone())
                    .map_err(|error| format!("{}/{name}: {error}", self.path))
            })
            .transpose()
    }

    /// The name of the object, or what it is when the file has no name.
    pub(crate) fn label(&self, kind: &str) -> String {
        self.attributes
            .get(LABEL)
            .and_then(Value::as_str)
            .map_or_else(
                || {
                    let short: String = self.path.chars().take(8).collect();
                    format!("{kind} {short}")
                },
                str::to_owned,
            )
    }

    fn scan(&self, slot: u64, folder: &Path) -> Result<(Scan, ClassVisibility), String> {
        let data: ScanData = self
            .get(SCAN)?
            .ok_or_else(|| format!("scan {} has no file", self.path))?;
        crate::ifcx_scans::check_relative(&data.path).map_err(|error| error.to_string())?;
        let transform = match self.attributes.get(TRANSFORM) {
            None => CloudTransform::default(),
            Some(value) => serde_json::from_value::<[[f64; 4]; 4]>(value["transform"].clone())
                .ok()
                .and_then(placement)
                .ok_or_else(|| {
                    format!(
                        "scan {} is turned in the file; this version only moves and scales scans",
                        data.path
                    )
                })?,
        };
        let deletions = match (
            data.deleted_points,
            data.deletions_digest,
            data.deletions_path,
        ) {
            (None | Some(0), None, None) => None,
            (Some(points), Some(digest), Some(file)) if points > 0 => {
                crate::ifcx_scans::check_relative(&file).map_err(|error| error.to_string())?;
                Some(Deletions {
                    points,
                    digest,
                    file,
                })
            }
            _ => {
                return Err(format!(
                    "scan {} has deleted points, and the file does not say which",
                    data.path
                ))
            }
        };
        let mesh = match (data.mesh_triangles, data.mesh_sha256, data.mesh_path) {
            (None, None, None) => None,
            (Some(triangles), Some(sha256), Some(file)) => {
                crate::ifcx_scans::check_relative(&file).map_err(|error| error.to_string())?;
                Some(MeshFile {
                    triangles,
                    sha256,
                    file,
                    visible: !data.mesh_hidden,
                })
            }
            _ => {
                return Err(format!(
                    "scan {} has a mesh, and the file does not say which",
                    data.path
                ))
            }
        };
        let colours = match (data.coloured_points, data.colours_sha256, data.colours_path) {
            (None, None, None) => None,
            (Some(points), Some(sha256), Some(file)) => {
                crate::ifcx_scans::check_relative(&file).map_err(|error| error.to_string())?;
                Some(ColourFile {
                    points,
                    sha256,
                    file,
                })
            }
            _ => {
                return Err(format!(
                    "scan {} has photo colours, and the file does not say which",
                    data.path
                ))
            }
        };
        let faces = match (data.faces, data.faces_sha256, data.faces_path) {
            (None, None, None) => None,
            (Some(count), Some(sha256), Some(file)) => {
                crate::ifcx_scans::check_relative(&file).map_err(|error| error.to_string())?;
                Some(FaceFile {
                    count,
                    sha256,
                    file,
                    visible: !data.faces_hidden,
                })
            }
            _ => {
                return Err(format!(
                    "scan {} has detected faces, and the file does not say which",
                    data.path
                ))
            }
        };
        let texture = match (
            data.mesh_texture_pages,
            data.mesh_texture_sha256,
            data.mesh_texture_path,
        ) {
            (None, None, None) => None,
            (Some(pages), Some(sha256), Some(file)) if mesh.is_some() => {
                crate::ifcx_scans::check_relative(&file).map_err(|error| error.to_string())?;
                Some(TextureFile {
                    pages,
                    sha256,
                    file,
                    visible: !data.mesh_texture_hidden,
                })
            }
            _ => {
                return Err(format!(
                    "scan {} has a texture, and the file does not say which or of which mesh",
                    data.path
                ))
            }
        };
        let mut classes = ClassVisibility::default();
        for code in data.hidden_classes {
            classes.set(code, false);
        }
        let scan = Scan {
            id: self.path.clone(),
            slot,
            path: data
                .path
                .split('/')
                .fold(folder.to_path_buf(), |path, part| path.join(part)),
            relative: data.path,
            sha256: data.sha256,
            transform,
            visible: self
                .attributes
                .get(VISIBILITY)
                .is_none_or(|value| value["visibility"] != "invisible"),
            deletions,
            mesh,
            colours,
            faces,
            texture,
        };
        Ok((scan, classes))
    }
}

/// The move and scale in a matrix with the translation in its last row, when
/// it does nothing else.
pub(crate) fn placement(matrix: [[f64; 4]; 4]) -> Option<CloudTransform> {
    let straight = (0..4).all(|row| {
        (0..4).all(|column| row == column || (row == 3 && column < 3) || matrix[row][column] == 0.0)
    });
    let scale = [matrix[0][0], matrix[1][1], matrix[2][2]];
    let finite = matrix.iter().flatten().all(|value| value.is_finite());
    (straight && finite && matrix[3][3] == 1.0 && !scale.contains(&0.0)).then_some(CloudTransform {
        scale,
        offset: [matrix[3][0], matrix[3][1], matrix[3][2]],
    })
}

/// The nodes by path, in the order of the file.
pub(crate) fn compose(data: &[Value]) -> Result<Vec<Node>, String> {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut nodes: Vec<Node> = Vec::new();
    for part in data {
        let path = part["path"].as_str().ok_or("a node has no path")?;
        let place = *places.entry(path.to_owned()).or_insert(nodes.len());
        if place == nodes.len() {
            nodes.push(Node {
                path: path.to_owned(),
                attributes: Map::new(),
                children: BTreeMap::new(),
            });
        }
        let node = &mut nodes[place];
        for (name, value) in part["attributes"].as_object().into_iter().flatten() {
            if value.is_null() {
                node.attributes.remove(name);
            } else {
                node.attributes.insert(name.clone(), value.clone());
            }
        }
        for (name, value) in part["children"].as_object().into_iter().flatten() {
            match value.as_str() {
                Some(child) => {
                    node.children.insert(name.clone(), child.to_owned());
                }
                None => {
                    node.children.remove(name);
                }
            }
        }
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_and_turns_come_back() {
        for moment in [1, 951_782_400, 1_798_000_000, 4_107_542_399] {
            assert_eq!(seconds(time(moment).as_ref()), moment);
        }
        assert_eq!(time(0), None);
        assert_eq!(seconds(Some(&"yesterday".into())), 0);
        for turn in [22.5, -179.9, 0.1, 33.333_333_3] {
            assert_eq!(degrees(radians(turn)), turn);
            assert_eq!(radians(degrees(radians(turn))), radians(turn));
        }
    }

    #[test]
    fn only_a_move_and_a_scale_are_a_placement() {
        let mut matrix = [
            [2.0, 0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
            [5.0, 6.0, 7.0, 1.0],
        ];
        assert_eq!(placement(matrix).unwrap().offset, [5.0, 6.0, 7.0]);
        matrix[0][1] = 0.1;
        assert!(placement(matrix).is_none());
    }
}
