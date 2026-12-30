//! Local JSON command bridge for the native GUI. No script evaluation or webview.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

const MAX_BODY_BYTES: u64 = 64 * 1024;

/// The name of the contract, in the discovery file and in `/info`. It stays
/// while every change is additive: commands and fields are added, none is
/// taken away or renamed.
pub const API_NAME: &str = "native-rust-v1";

/// Raised by one with every release that adds a command or a field, or
/// changes what a command does; API.md lists the revisions under API
/// changes.
pub const API_REVISION: u64 = 20;

/// How many `/exec` requests wait for the window at once. `/health` and
/// `/info` are answered by the thread that takes the requests, so they do
/// not wait behind a command.
const EXEC_WORKERS: usize = 4;

/// How long a request waits for the window to answer its command.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum ApiCommand {
    Status,
    Job {
        id: String,
    },
    Open {
        path: PathBuf,
    },
    /// Saves the open project, or a new one at `path`.
    SaveProject {
        path: Option<PathBuf>,
        /// Only the command session may authorise replacing another project.
        #[serde(skip)]
        overwrite: bool,
    },
    CancelImport {
        id: u64,
    },
    Remove {
        index: usize,
    },
    SetActive {
        index: usize,
    },
    SetVisible {
        index: usize,
        visible: bool,
    },
    Camera {
        preset: String,
    },
    SetCamera {
        yaw: f32,
        pitch: f32,
        zoom: f32,
        pan: [f32; 2],
        /// Left out keeps the orbit point; `null` turns about the centre of
        /// the scene again.
        #[serde(default, deserialize_with = "given_point")]
        orbit_point: Option<Option<[f64; 3]>>,
    },
    PickOrbitPoint {
        pointer: [f32; 2],
    },
    Orbit {
        yaw: f32,
        pitch: f32,
    },
    OpenPanorama {
        index: usize,
        station: usize,
    },
    SetPanorama {
        yaw: f32,
        pitch: f32,
        field_of_view: f32,
    },
    Walk {
        eye: [f64; 3],
        yaw: f32,
        pitch: f32,
    },
    ClosePanorama,
    /// The photos of a layer that are not those of its stations.
    ListPhotos {
        /// The layer; without it the active layer when it has photos, else
        /// the first layer with photos.
        #[serde(default)]
        layer: Option<usize>,
    },
    EnterPhoto {
        /// Zero-based place of the photo in `list_photos`.
        index: usize,
        #[serde(default)]
        layer: Option<usize>,
    },
    PhotoBlend {
        /// 0 shows the points only, 1 the photo only.
        value: f32,
    },
    SetPhotoCompare {
        enabled: bool,
    },
    SetPhotoSplit {
        ratio: f32,
        #[serde(default)]
        vertical: Option<bool>,
    },
    NextPhoto,
    PreviousPhoto,
    AddPanorama {
        path: PathBuf,
        #[serde(default)]
        layer: Option<usize>,
        #[serde(flatten)]
        camera: crate::photo_editor::Camera,
    },
    EditPhoto {
        index: usize,
        #[serde(default)]
        layer: Option<usize>,
        #[serde(flatten)]
        camera: crate::photo_editor::Camera,
    },
    DeletePhoto {
        index: usize,
        #[serde(default)]
        layer: Option<usize>,
    },
    RegistrationSetup {
        fixed: usize,
        moving: usize,
    },
    RegistrationPair {
        fixed: [f64; 3],
        moving: [f64; 3],
    },
    RegistrationFit,
    RegistrationRefine,
    RegistrationExport {
        path: PathBuf,
        #[serde(default)]
        merge: bool,
        #[serde(default)]
        keep_stations_photos: Option<bool>,
    },
    RegistrationMatrix,
    RegistrationSetMatrix {
        transform: pointcloud_core::scene_transform::SceneTransform,
    },
    CancelRegistration,
    ZoomAll,
    FitScanPoses,
    SetScanPosesVisible {
        visible: bool,
    },
    ListCameraViews,
    SaveCameraView {
        /// Empty or absent for the next free "View N".
        #[serde(default)]
        name: String,
    },
    UpdateCameraView {
        name: String,
    },
    RenameCameraView {
        name: String,
        new_name: String,
    },
    RestoreCameraView {
        name: String,
    },
    DeleteCameraView {
        name: String,
    },
    AddNote {
        point: [f64; 3],
        text: String,
    },
    AddLine {
        from: [f64; 3],
        to: [f64; 3],
    },
    /// Remove an annotation: of the active view by its `index`, or of a
    /// drawing or a sheet by its `id`.
    DeleteAnnotation {
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        drawing: Option<String>,
        #[serde(default)]
        sheet: Option<String>,
    },
    SetAnnotationTool {
        /// `note`, `line`, or null to leave the tool.
        tool: Option<String>,
    },
    AnnotateScreen {
        pointer: [f32; 2],
    },
    SubmitNote {
        text: String,
    },
    ExportBcf {
        path: PathBuf,
    },
    SetTheme {
        theme: String,
    },
    SetLanguage {
        /// `auto` for the language of the system, `en`, or the code of a
        /// translation such as `nl`.
        language: String,
    },
    SetRibbonTab {
        /// `start` shows the sole ribbon; legacy `view` opens the controls
        /// beneath the view cube without changing the active ribbon tab.
        tab: String,
    },
    SetColor {
        mode: String,
    },
    SetClassVisible {
        code: u8,
        visible: bool,
    },
    SetPointSize {
        size: f32,
    },
    SetEyeDome {
        enabled: bool,
    },
    SetEyeDomeStrength {
        strength: f32,
    },
    SetBudget {
        points: u32,
    },
    SetSection {
        min: [f64; 3],
        max: [f64; 3],
        /// Degrees counter-clockwise from above about the vertical through
        /// the centre of the box; absent for an axis-aligned box.
        rotation: Option<f64>,
    },
    ClearSection,
    /// How the cut of a mesh by the section box is filled; what is left out
    /// is kept.
    SetSectionFill {
        fill_cut: Option<bool>,
        /// `#rrggbb`.
        color: Option<String>,
        /// Metres, from 0.01 to 2.
        max_thickness: Option<f64>,
    },
    /// Turn the section box along the walls inside it.
    AlignSectionToWalls,
    SelectWorld {
        min: [f64; 3],
        max: [f64; 3],
    },
    PickScreen {
        pointer: [f32; 2],
        radius: Option<f32>,
    },
    CancelSelection,
    ClearSelection,
    Measure {
        mode: String,
        points: Vec<[f64; 3]>,
    },
    ClearMeasure,
    ZoomSelection,
    DeleteSelection,
    UndoDelete,
    RedoDelete,
    Thin {
        percent: u8,
    },
    Translate {
        offset: [f64; 3],
    },
    Scale {
        factors: [f64; 3],
    },
    CancelScale,
    BuildIndex,
    CancelIndex,
    SetAutoIndex {
        enabled: bool,
    },
    /// The settings of the 3D surface; a field that is left out keeps what
    /// Properties has.
    SetSurfaceSettings {
        max_vertices: Option<usize>,
        neighbors: Option<usize>,
        edge_factor: Option<f64>,
        mesh_size: Option<f64>,
    },
    ResetTransform,
    Mesh {
        /// `terrain`, `surface` or `closed`.
        mode: String,
        /// Absolute destination: `.obj` for a terrain mesh or a 3D surface.
        /// A closed mesh needs none; with one (`.obj`, `.ply` or `.stl`) it
        /// is also written there.
        #[serde(default)]
        path: Option<PathBuf>,
        /// Settings of a closed mesh; refused with the other modes.
        #[serde(flatten)]
        options: crate::closed_mesh::ClosedMeshOptions,
    },
    SetClosedMeshSettings {
        #[serde(flatten)]
        options: crate::closed_mesh::ClosedMeshOptions,
    },
    CancelMesh,
    ExportMesh {
        /// Absolute destination; its extension (`.obj`, `.ply` or `.stl`)
        /// chooses the format.
        path: PathBuf,
    },
    TextureMesh {
        path: PathBuf,
        #[serde(default)]
        texel_size: Option<f64>,
        #[serde(default)]
        max_resolution: Option<u32>,
        #[serde(default)]
        source: Option<crate::mesh_export::TextureSource>,
    },
    CancelTextureMesh,
    SetTexturePreview {
        #[serde(default)]
        layer: Option<usize>,
        visible: bool,
    },
    SetFaceSettings {
        #[serde(flatten)]
        options: crate::faces::FaceOptions,
    },
    DetectFaces {
        /// Settings of the Detect faces block; those left out keep what the
        /// block has.
        #[serde(flatten)]
        options: crate::faces::FaceOptions,
    },
    CancelDetectFaces,
    /// Colour the points of a layer from its photos.
    ColourFromPhotos {
        /// The layer and the settings of the Colour from photos block;
        /// settings left out keep what the block has.
        #[serde(flatten)]
        options: crate::photo_colours::ColourOptions,
    },
    CancelColourFromPhotos,
    /// Take the photo colours of a layer away, as Remove photo colours does.
    ClearPhotoColours {
        /// The layer; without it the active layer.
        #[serde(default)]
        layer: Option<usize>,
    },
    ListFaces {
        /// Whether every face comes with its outline and the answer with the
        /// edges between the faces.
        #[serde(default)]
        boundaries: bool,
    },
    SelectFace {
        /// The number of the face to highlight; null or absent for none.
        #[serde(default)]
        id: Option<u32>,
    },
    ExportFaces {
        /// Absolute destination; its extension (`.json` or `.obj`) chooses
        /// the format.
        path: PathBuf,
    },
    ClearFaces,
    Export {
        path: PathBuf,
        expected_source: Option<PathBuf>,
    },
    ExportRecap {
        path: PathBuf,
    },
    ExportSection {
        path: PathBuf,
    },
    ExportSelection {
        path: PathBuf,
    },
    ExportMinusSelection {
        path: PathBuf,
    },
    ExportDrawing {
        /// Absolute destination; its extension (`.dxf` or `.dwg`) chooses
        /// the format.
        path: PathBuf,
        #[serde(flatten)]
        options: crate::drawing::DrawingOptions,
    },
    PreviewDrawing {
        #[serde(flatten)]
        options: crate::drawing::DrawingOptions,
    },
    ClearDrawingPreview,
    CancelDrawing,
    /// Show the Drawing view in the main area, or the 3D scene again.
    DrawingView {
        show: bool,
    },
    /// Show or hide the section drawing controls in Properties.
    SetSectionDrawingPanel {
        open: bool,
    },
    /// Read a DXF or DWG file into the Drawing view and show it.
    OpenDrawing {
        path: PathBuf,
    },
    DrawingZoomExtents,
    SetDrawingLayer {
        /// The name of a layer of the drawing, any case, or `*` for all.
        layer: String,
        visible: bool,
    },
    /// Make a plan, an elevation or a section as Create 2D plan /
    /// elevation / section does.
    CreateDrawing {
        #[serde(flatten)]
        options: CreateDrawingOptions,
    },
    /// The drawings of Create 2D made from an open scan, and the previews,
    /// exports and files of this session.
    ListDrawings,
    /// Show a drawing of Create 2D by its name, made again when it is not
    /// made yet in this session.
    ShowDrawing {
        name: String,
    },
    DeleteDrawing {
        name: String,
    },
    /// Open or collapse a group of the Project Browser.
    SetBrowserGroup {
        group: String,
        open: bool,
    },
    /// The tabs above the main area, in their order, and the active one.
    ListTabs,
    /// Document ownership and pane layout, without opening source files.
    ListPanes,
    TearOffTab,
    DockPaneWindow {
        window: u64,
    },
    /// Split the currently displayed tab into a new pane of the same window.
    SplitPane {
        side: crate::document_panes::layout::Side,
    },
    SetPaneLinked {
        pane: u64,
        linked: bool,
    },
    /// Show an open tab, by its place as `list_tabs` gives it or by its
    /// name, as a click on it does.
    ShowTab {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Close an open tab as its × does; its view or drawing stays.
    CloseTab {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Set the crop region of a drawing of Create 2D, which is made again.
    SetSheetCrop {
        #[serde(flatten)]
        options: crate::drawing_crop::SheetCropOptions,
    },
    /// Place a text, a dimension, a leader or a line on a drawing of VIEWS.
    AnnotateDrawing {
        #[serde(flatten)]
        options: crate::drawing_notes::AnnotateOptions,
    },
    /// Place a text or a line on the paper of a sheet.
    AnnotateSheet {
        #[serde(flatten)]
        options: crate::drawing_notes::AnnotateOptions,
    },
    /// Write a drawing of VIEWS with its annotations as DXF or DWG.
    ExportDrawingFile {
        #[serde(default)]
        name: Option<String>,
        path: PathBuf,
    },
    /// Lock a saved view, a drawing or a viewport on a sheet, or unlock it.
    LockView {
        #[serde(flatten)]
        options: crate::locks::LockOptions,
    },
    UnlockView {
        #[serde(flatten)]
        options: crate::locks::LockOptions,
    },
    /// The sheets of SHEETS with the views placed on them.
    ListSheets,
    CreateSheet {
        #[serde(flatten)]
        options: crate::layouts::SheetOptions,
    },
    UpdateSheet {
        #[serde(flatten)]
        options: crate::layouts::SheetOptions,
    },
    DuplicateSheet {
        #[serde(default)]
        sheet: Option<String>,
    },
    DeleteSheet {
        #[serde(default)]
        sheet: Option<String>,
    },
    ShowSheet {
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Place a saved view or a drawing on a sheet.
    PlaceView {
        #[serde(flatten)]
        options: crate::layouts::PlaceOptions,
    },
    UpdateViewport {
        #[serde(flatten)]
        options: crate::layouts::ViewportOptions,
    },
    RemoveViewport {
        #[serde(default)]
        sheet: Option<String>,
        viewport: crate::layouts::ViewportRef,
    },
    /// Write a sheet as a PDF.
    ExportSheetPdf {
        #[serde(default)]
        sheet: Option<String>,
        path: PathBuf,
    },
    /// Duplicate a row of VIEWS: the 3D model, a saved view or a drawing.
    DuplicateView {
        name: String,
        /// `model`, `view` or `drawing`; without it a saved view of that
        /// name, else a drawing, else the 3D model.
        #[serde(default)]
        kind: Option<String>,
    },
    /// Select or deselect the crop region of the drawing shown, as a click
    /// on its outline or Escape does.
    SelectCropRegion {
        selected: bool,
    },
    /// Drag a handle of the crop region of the drawing shown, as the
    /// pointer does.
    DragCropHandle {
        handle: String,
        to: [f64; 2],
        #[serde(default = "applied")]
        release: bool,
    },
    /// Turn what RO turns: the crop region of a plan, or the section box.
    RotateCrop {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        degrees: Option<f64>,
        #[serde(default = "applied")]
        apply: bool,
    },
    OpenInCadViewer {
        /// Absolute `.dxf` or `.dwg` file; without it the last one a drawing,
        /// faces or mesh export wrote.
        #[serde(default)]
        path: Option<PathBuf>,
    },
    MergeVisible {
        path: PathBuf,
        #[serde(default)]
        keep_stations_photos: Option<bool>,
    },
    CancelMerge,
    Bag3d {
        /// The area as `[xmin, ymin, xmax, ymax]` in RD New (EPSG:28992).
        bbox: [f64; 4],
        /// `1.2`, `1.3` or `2.2`.
        lod: String,
        path: PathBuf,
    },
    CancelBag3d,
    ListExtensions,
    SetExtensionEnabled {
        id: String,
        enabled: bool,
    },
    /// Copy and check an extension from a folder or a `.zip` archive and
    /// ask the user in the window to confirm its install.
    InstallExtension {
        path: PathBuf,
    },
    /// Start an installed extension, as a click on its button does.
    RunExtension {
        id: String,
        /// The id of a ribbon button or a File view tile of the extension,
        /// whose arguments are added; without it none are.
        #[serde(default)]
        entry: Option<String>,
    },
    StopExtension {
        id: String,
    },
    /// Show a message in the status bar.
    ShowMessage {
        text: String,
    },
    /// Show how far a task is in the status bar.
    ReportProgress {
        percent: f64,
        #[serde(default)]
        text: Option<String>,
    },
    /// Ask the user for a path with a dialog of the window.
    ChoosePath {
        #[serde(flatten)]
        options: PathRequest,
    },
    /// What the window shows: the active scan, the selection, the section
    /// box and the view or drawing shown.
    Context,
    FileView {
        open: bool,
        /// The page to show, with `open: true`; without it the File view
        /// opens on its first page or keeps the page it shows.
        #[serde(default)]
        page: Option<String>,
    },
    /// Show the card of Mesh Pointcloud, with a method and on a step, or
    /// take it away.
    MeshWizard {
        open: bool,
        /// `method`, `options` or `run`, with `open: true`; without it the
        /// card shows the step it showed last, or the Run step of a job
        /// that runs.
        #[serde(default)]
        step: Option<String>,
        /// `closed`, `terrain`, `surface` or `faces`, with `open: true`.
        #[serde(default)]
        method: Option<String>,
    },
    MeshToPlansView {
        open: bool,
        /// The step to show, with `open: true`; without it the wizard keeps
        /// the step it shows.
        #[serde(default)]
        step: Option<String>,
        /// With `open: true`, whether the wizard is shown as the strip
        /// above the scene instead of as the card; without it the card.
        #[serde(default)]
        minimized: Option<bool>,
    },
    MeshToPlansAction {
        /// `run`, `run_all`, `confirm`, `skip`, `cancel`, `back` or `next`:
        /// what the buttons of the card do, on the step it shows.
        action: String,
        /// The folder of a new project, before step 0 first ran.
        #[serde(default)]
        folder: Option<PathBuf>,
    },
    MeshToPlansLevel {
        /// The id of a level of step 0, as `status` lists it; not for `add`.
        #[serde(default)]
        level: Option<String>,
        /// `select` (the default), `show`, `set_peil`, `add`, `merge` or
        /// `remove`.
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        name: Option<String>,
        /// The cut of its plan above its floor, in metres.
        #[serde(default)]
        cut_height: Option<f64>,
        /// Where its floor goes, in metres above P.
        #[serde(default)]
        floor_above_p: Option<f64>,
    },
    Screenshot {
        /// Absolute `.png` path to write the image to.
        path: Option<PathBuf>,
        /// Whether the answer carries the PNG as base64; without a path it does.
        base64: Option<bool>,
        /// Longest edge of the image in pixels.
        max_edge: Option<u32>,
        /// The whole window, with ribbon, panels and status bar, instead of
        /// the scene.
        #[serde(default)]
        window: bool,
    },
}

/// The dialog `choose_path` shows.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PathRequest {
    /// `open` for an existing file, `save` for a file to write, or
    /// `folder`.
    pub mode: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub filters: Vec<PathFilter>,
    /// The name a save dialog proposes.
    #[serde(default)]
    pub file_name: Option<String>,
    /// The folder the dialog starts in.
    #[serde(default)]
    pub directory: Option<PathBuf>,
}

/// A kind of file a dialog of `choose_path` offers.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathFilter {
    pub name: String,
    /// Extensions without the dot, such as `csv`.
    pub extensions: Vec<String>,
}

/// A turn of `rotate_crop` is applied unless asked otherwise.
fn applied() -> bool {
    true
}

/// The choices of `create_drawing`, those of the Create 2D dialog. Each one
/// left out keeps what the dialog starts with.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CreateDrawingOptions {
    /// `plan`, `elevation` or `section`.
    pub kind: String,
    pub straight_lines: Option<bool>,
    pub line_tolerance: Option<f64>,
    pub line_min_length: Option<f64>,
    pub square: Option<bool>,
    /// `model`, `section_box` or the name of a saved view of the active scan
    /// with a section box.
    #[serde(default)]
    pub basis: Option<String>,
    /// `front`, `back`, `left` or `right`, for an elevation or a section.
    #[serde(default)]
    pub side: Option<String>,
    /// The height of the cut of a plan made from the model.
    #[serde(default)]
    pub height: Option<f64>,
    /// Where a section made from the model cuts, along the axis it looks.
    #[serde(default)]
    pub position: Option<f64>,
    #[serde(default)]
    pub thickness: Option<f64>,
    /// The points used, in percent: 0.1 to 100.
    #[serde(default)]
    pub sample_percent: Option<f64>,
    /// The name of the drawing; without one it is named as the dialog
    /// names it.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ApiRequest {
    pub command: ApiCommand,
    pub reply: Sender<Value>,
}

/// A request as the server hands it to the window, with the extension whose
/// token sent it; `None` for the token of the discovery file.
pub struct Delivery {
    pub request: ApiRequest,
    pub caller: Option<String>,
}

/// The commands an extension may always send with the token of its run:
/// they act on that run, or on nothing but the status bar and a dialog.
pub const EXTENSION_COMMANDS: [&str; 5] = [
    "show_message",
    "report_progress",
    "context",
    "choose_path",
    "job",
];

/// What the token of a run of an extension may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub extension: String,
    /// The commands it declared; `None` when it declared every command.
    pub commands: Option<BTreeSet<String>>,
}

impl Grant {
    pub fn allows(&self, command: &str) -> bool {
        EXTENSION_COMMANDS.contains(&command)
            || self
                .commands
                .as_ref()
                .is_none_or(|commands| commands.contains(command))
    }
}

/// The tokens of the runs of extensions, besides the token of the
/// discovery file: the window adds one when a run starts and takes it away
/// when the run ends.
#[derive(Clone, Debug, Default)]
pub struct Grants(Arc<Mutex<HashMap<String, Grant>>>);

impl Grants {
    pub fn insert(&self, token: String, grant: Grant) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, grant);
    }

    pub fn remove(&self, token: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(token);
    }

    fn get(&self, token: &str) -> Option<Grant> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(token)
            .cloned()
    }
}

/// Owner access and GUI liveness are independent: pausing MCP must not make
/// a healthy managed desktop look crashed to its container supervisor.
struct AccessState {
    enabled: AtomicBool,
    last_gui_tick: Mutex<Option<Instant>>,
}

impl AccessState {
    fn gui_responsive(&self) -> bool {
        self.last_gui_tick
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|tick| tick.elapsed() <= Duration::from_secs(30))
    }
}

pub struct ApiHandle {
    pub port: u16,
    pub grants: Grants,
    discovery_path: PathBuf,
    access: Arc<AccessState>,
}

impl ApiHandle {
    pub fn mark_gui_alive(&self) {
        *self
            .access
            .last_gui_tick
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.access.enabled.store(enabled, Ordering::SeqCst);
    }
    pub fn is_enabled(&self) -> bool {
        self.access.enabled.load(Ordering::SeqCst)
    }
}

impl Drop for ApiHandle {
    fn drop(&mut self) {
        *self
            .access
            .last_gui_tick
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let _ = fs::remove_file(&self.discovery_path);
    }
}

/// A field that tells "left out" from `null`.
fn given_point<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<[f64; 3]>>, D::Error> {
    Option::<[f64; 3]>::deserialize(deserializer).map(Some)
}

pub fn discovery_directory() -> PathBuf {
    crate::preferences::config_directory()
        .unwrap_or_else(|| std::env::temp_dir().join("open-pointcloud-studio-native"))
        .join("instances")
}

fn remove_stale_instances(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("instance-") && name.ends_with(".json"))
        {
            continue;
        }
        let port = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| value["port"].as_u64())
            .and_then(|port| u16::try_from(port).ok());
        let alive = port.is_some_and(|port| {
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_ok()
        });
        if !alive {
            let _ = fs::remove_file(path);
        }
    }
}

/// Milliseconds since 1970, the start time a discovery file records.
fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

fn write_discovery(port: u16, token: &str, started: u64) -> Result<PathBuf, String> {
    let directory = discovery_directory();
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    remove_stale_instances(&directory);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    let path = directory.join(format!("instance-{}.json", std::process::id()));
    let mut temporary =
        tempfile::NamedTempFile::new_in(&directory).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    serde_json::to_writer(
        &mut temporary,
        &json!({
            "pid": std::process::id(),
            "port": port,
            "token": token,
            "api": API_NAME,
            "started": started,
        }),
    )
    .map_err(|error| error.to_string())?;
    temporary
        .persist(&path)
        .map_err(|error| error.to_string())?;
    Ok(path)
}

fn respond(request: Request, status: u16, body: Value) {
    // The charset is named, so that every client reads paths and texts
    // outside ASCII as they are.
    let content_type = Header::from_bytes(b"Content-Type", b"application/json; charset=utf-8")
        .expect("valid JSON content type");
    let response = Response::from_string(body.to_string())
        .with_status_code(status)
        .with_header(content_type);
    let _ = request.respond(response);
}

/// What `GET /info` answers: which window this is, and the commands it
/// knows.
fn info(port: u16, started: u64) -> Value {
    let mut commands = crate::mcp::command_names();
    commands.sort_unstable();
    json!({
        "pid": std::process::id(),
        "port": port,
        "version": env!("CARGO_PKG_VERSION"),
        "api": API_NAME,
        "api_revision": API_REVISION,
        "commands": commands,
        "started": started,
    })
}

/// An `/exec` request with a valid token, and what that token may send:
/// `None` for the token of the discovery file.
type Accepted = (Request, Option<Grant>);

/// Answer a request on the thread that takes them, or pass an `/exec`
/// request with a valid token on to the threads that wait for the window.
fn route(
    request: Request,
    port: u16,
    started: u64,
    token: &str,
    grants: &Grants,
    exec: &mpsc::Sender<Accepted>,
    access: &AccessState,
) {
    match (request.method(), request.url()) {
        (&Method::Get, "/health") => respond(request, 200, json!({"status": "ok"})),
        (&Method::Get, "/gui-health") => {
            let alive = access.gui_responsive();
            respond(
                request,
                if alive { 200 } else { 503 },
                json!({"status": if alive {"ok"} else {"unavailable"}}),
            );
        }
        (&Method::Get, "/info") => {
            let mut value = info(port, started);
            value["mcp_enabled"] = json!(access.enabled.load(Ordering::SeqCst));
            respond(request, 200, value);
        }
        (&Method::Post, "/eval") => respond(
            request,
            410,
            json!({"error": "JavaScript evaluation is unavailable; use typed /exec commands"}),
        ),
        (&Method::Post, "/exec") => {
            let given = request
                .headers()
                .iter()
                .find(|header| header.field.to_string().eq_ignore_ascii_case("X-OPS-Token"))
                .map(|header| header.value.as_str().to_owned());
            // The token of the discovery file may send every command; that
            // of a run of an extension the commands the extension declared.
            let grant = match given {
                Some(given) if given == token => Some(None),
                Some(given) => grants.get(&given).map(Some),
                None => None,
            };
            let Some(grant) = grant else {
                respond(request, 403, json!({"error": "invalid API token"}));
                return;
            };
            // Extension runs use their own grants and continue while external
            // access is paused. The owner/discovery token is used by MCP/API.
            if grant.is_none() && !access.enabled.load(Ordering::SeqCst) {
                respond(
                    request,
                    503,
                    json!({"error": "MCP/API access is paused in the status bar"}),
                );
                return;
            }
            if let Err(mpsc::SendError((request, _))) = exec.send((request, grant)) {
                respond(request, 503, json!({"error": "native GUI is unavailable"}));
            }
        }
        _ => respond(request, 404, json!({"error": "unknown endpoint"})),
    }
}

/// Read the command of an accepted `/exec` request, hand it to the window
/// and answer with the window's answer, or with HTTP 504 when that does not
/// come in time. The command is carried out then all the same: it is in the
/// queue of the window, which carries out commands one after another.
fn execute(mut request: Request, grant: Option<Grant>, sender: &UnboundedSender<Delivery>) {
    let mut body = Vec::new();
    let read = request
        .as_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body);
    if let Err(error) = read {
        respond(request, 400, json!({"error": error.to_string()}));
        return;
    }
    if body.len() as u64 > MAX_BODY_BYTES {
        respond(request, 413, json!({"error": "request body is too large"}));
        return;
    }
    if let Some(grant) = &grant {
        let name = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|value| value["command"].as_str().map(str::to_owned))
            .unwrap_or_default();
        if !grant.allows(&name) {
            let error = format!(
                "extension {} does not declare the command {name} in uses.commands of its extension.json",
                grant.extension
            );
            respond(request, 403, json!({ "error": error }));
            return;
        }
    }
    let command = match serde_json::from_slice::<ApiCommand>(&body) {
        Ok(command) => command,
        Err(error) => {
            respond(request, 400, json!({"error": error.to_string()}));
            return;
        }
    };
    let (reply, receiver) = mpsc::channel();
    let delivery = Delivery {
        request: ApiRequest { command, reply },
        caller: grant.map(|grant| grant.extension),
    };
    if sender.send(delivery).is_err() {
        respond(request, 503, json!({"error": "native GUI is unavailable"}));
        return;
    }
    match receiver.recv_timeout(ANSWER_TIMEOUT) {
        Ok(body) => respond(request, 200, body),
        Err(_) => respond(request, 504, json!({"error": "native GUI did not respond"})),
    }
}

/// Tests that start a server hold this while it runs: a process has one
/// server, and its discovery file is named after the process.
#[cfg(test)]
pub(crate) fn one_server_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn start(
    requested_port: Option<u16>,
) -> Result<(UnboundedReceiver<Delivery>, ApiHandle), String> {
    let listener = TcpListener::bind(("127.0.0.1", requested_port.unwrap_or(0)))
        .map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let server = Server::from_listener(listener, None).map_err(|error| error.to_string())?;
    let token = uuid::Uuid::new_v4().to_string();
    let started = unix_millis();
    let discovery_path = write_discovery(port, &token, started)?;
    let (sender, receiver) = unbounded_channel();
    let grants = Grants::default();
    let served = grants.clone();
    let access = Arc::new(AccessState {
        enabled: AtomicBool::new(crate::preferences::load().mcp_enabled),
        last_gui_tick: Mutex::new(None),
    });
    let served_access = Arc::clone(&access);
    let (exec, accepted) = mpsc::channel::<Accepted>();
    let accepted = Arc::new(Mutex::new(accepted));
    for _ in 0..EXEC_WORKERS {
        let accepted = Arc::clone(&accepted);
        let sender = sender.clone();
        thread::spawn(move || loop {
            // The queue is locked only while this thread waits for a request.
            let next = {
                let queue = accepted.lock().unwrap_or_else(PoisonError::into_inner);
                queue.recv()
            };
            match next {
                Ok((request, grant)) => execute(request, grant, &sender),
                Err(_) => break,
            }
        });
    }
    thread::spawn(move || {
        for request in server.incoming_requests() {
            route(
                request,
                port,
                started,
                &token,
                &served,
                &exec,
                &served_access,
            );
        }
    });
    Ok((
        receiver,
        ApiHandle {
            port,
            grants,
            discovery_path,
            access,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pausing_owner_access_keeps_discovery_and_extension_grants_working() {
        let _turn = one_server_at_a_time();
        let (mut receiver, handle) = start(Some(0)).unwrap();
        let discovery: Value =
            serde_json::from_slice(&fs::read(&handle.discovery_path).unwrap()).unwrap();
        let token = discovery["token"].as_str().unwrap();
        let url = format!("http://127.0.0.1:{}", handle.port);
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        assert_eq!(
            client
                .get(format!("{url}/gui-health"))
                .send()
                .unwrap()
                .status(),
            503
        );
        handle.mark_gui_alive();
        handle.set_enabled(false);
        assert_eq!(
            client
                .get(format!("{url}/gui-health"))
                .send()
                .unwrap()
                .status(),
            200
        );
        *handle.access.last_gui_tick.lock().unwrap() =
            Some(Instant::now() - Duration::from_secs(31));
        assert_eq!(
            client
                .get(format!("{url}/gui-health"))
                .send()
                .unwrap()
                .status(),
            503
        );
        handle.mark_gui_alive();
        let response = client
            .post(format!("{url}/exec"))
            .header("X-OPS-Token", token)
            .body(r#"{"command":"status"}"#)
            .send()
            .unwrap();
        assert_eq!(response.status(), 503);
        assert!(response.text().unwrap().contains("paused"));
        assert!(receiver.try_recv().is_err());
        let info: Value = serde_json::from_str(
            &client
                .get(format!("{url}/info"))
                .send()
                .unwrap()
                .text()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(info["mcp_enabled"], false);
        assert_eq!(
            client.get(format!("{url}/health")).send().unwrap().status(),
            200
        );
        assert_eq!(
            client
                .post(format!("{url}/exec"))
                .body(r#"{"command":"status"}"#)
                .send()
                .unwrap()
                .status(),
            403
        );
        handle.grants.insert(
            "extension-key".into(),
            Grant {
                extension: "test-extension".into(),
                commands: None,
            },
        );
        let replies = thread::spawn(move || {
            let extension = receiver.blocking_recv().unwrap();
            assert_eq!(extension.caller.as_deref(), Some("test-extension"));
            extension.request.reply.send(json!({"ok": true})).unwrap();
            let owner = receiver.blocking_recv().unwrap();
            assert!(owner.caller.is_none());
            owner.request.reply.send(json!({"ok": true})).unwrap();
        });
        assert_eq!(
            client
                .post(format!("{url}/exec"))
                .header("X-OPS-Token", "extension-key")
                .body(r#"{"command":"status"}"#)
                .send()
                .unwrap()
                .status(),
            200
        );
        handle.set_enabled(true);
        assert!(handle.is_enabled());
        assert_eq!(
            client
                .post(format!("{url}/exec"))
                .header("X-OPS-Token", token)
                .body(r#"{"command":"status"}"#)
                .send()
                .unwrap()
                .status(),
            200
        );
        replies.join().unwrap();
    }

    #[test]
    fn server_authenticates_and_delivers_a_typed_command() {
        let _turn = one_server_at_a_time();
        let (mut receiver, handle) = start(Some(0)).unwrap();
        let url = format!("http://127.0.0.1:{}", handle.port);
        let client = reqwest::blocking::Client::new();
        assert_eq!(
            serde_json::from_str::<Value>(
                &client
                    .get(format!("{url}/health"))
                    .send()
                    .unwrap()
                    .text()
                    .unwrap()
            )
            .unwrap()["status"],
            "ok"
        );
        assert_eq!(
            client
                .post(format!("{url}/exec"))
                .body(json!({"command": "status"}).to_string())
                .send()
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            client
                .post(format!("{url}/eval"))
                .body("return 1")
                .send()
                .unwrap()
                .status(),
            410
        );
        let discovery: Value =
            serde_json::from_slice(&fs::read(&handle.discovery_path).unwrap()).unwrap();
        let info: Value = serde_json::from_str(
            &client
                .get(format!("{url}/info"))
                .send()
                .unwrap()
                .text()
                .unwrap(),
        )
        .unwrap();
        assert!(discovery["started"]
            .as_u64()
            .is_some_and(|started| started > 0));
        assert_eq!(info["started"], discovery["started"]);
        assert_eq!(info["pid"], discovery["pid"]);
        assert_eq!(info["api"], API_NAME);
        assert_eq!(discovery["api"], API_NAME);
        assert_eq!(info["api_revision"], API_REVISION);
        // The commands the window knows, by name in sorted order.
        let commands: Vec<&str> = info["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert!(commands.windows(2).all(|pair| pair[0] < pair[1]));
        let mut known = crate::mcp::command_names();
        known.sort_unstable();
        assert_eq!(commands, known);
        assert!(commands.contains(&"status") && commands.contains(&"screenshot"));
        let token = discovery["token"].as_str().unwrap().to_owned();
        let send = thread::spawn(move || {
            client
                .post(format!("{url}/exec"))
                .header("X-OPS-Token", token)
                .body(json!({"command": "camera", "preset": "top"}).to_string())
                .send()
                .unwrap()
                .text()
                .map(|body| serde_json::from_str::<Value>(&body).unwrap())
                .unwrap()
        });
        // A machine busy with other tests may take a while to connect.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let request = loop {
            match receiver.try_recv() {
                Ok(delivery) => {
                    assert_eq!(delivery.caller, None);
                    break delivery.request;
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
                    if std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("no API request arrived: {error}"),
            }
        };
        assert!(matches!(request.command, ApiCommand::Camera { preset } if preset == "top"));
        request
            .reply
            .send(json!({"ok": true, "view": "TOP"}))
            .unwrap();
        assert_eq!(send.join().unwrap()["view"], "TOP");
        let discovery_path = handle.discovery_path.clone();
        drop(handle);
        assert!(!discovery_path.exists());
    }

    /// The next request the server hands to the window.
    fn delivered(receiver: &mut UnboundedReceiver<Delivery>) -> Delivery {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            match receiver.try_recv() {
                Ok(delivery) => return delivery,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
                    if std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("no API request arrived: {error}"),
            }
        }
    }

    #[test]
    fn api_md_lists_the_revision_of_the_api() {
        let document = include_str!("../../API.md");
        let (_, changes) = document.split_once("\n## API changes").unwrap();
        let revisions: Vec<u64> = changes
            .lines()
            .filter_map(|line| line.strip_prefix("| ")?.split_once(" |")?.0.parse().ok())
            .collect();
        assert_eq!(
            revisions.first(),
            Some(&API_REVISION),
            "the newest comes first"
        );
        assert!(revisions.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(changes.contains(&format!("`{API_NAME}`")));
    }

    #[test]
    fn health_and_info_answer_while_commands_wait_for_the_window() {
        let _turn = one_server_at_a_time();
        let (mut receiver, handle) = start(Some(0)).unwrap();
        let url = format!("http://127.0.0.1:{}", handle.port);
        let discovery: Value =
            serde_json::from_slice(&fs::read(&handle.discovery_path).unwrap()).unwrap();
        let token = discovery["token"].as_str().unwrap().to_owned();
        let exec = |body: Value| {
            let url = format!("{url}/exec");
            let token = token.clone();
            thread::spawn(move || {
                let response = reqwest::blocking::Client::new()
                    .post(url)
                    .header("X-OPS-Token", token)
                    .body(body.to_string())
                    .send()
                    .unwrap();
                serde_json::from_str::<Value>(&response.text().unwrap()).unwrap()
            })
        };
        // A command the window does not answer yet, as a screenshot that
        // waits for the points of its camera.
        let first = exec(json!({"command": "screenshot"}));
        let held = delivered(&mut receiver);
        // Shorter than the 10 seconds after which the held command would be
        // answered with 504, which would free a single waiting thread.
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap();
        for path in ["/health", "/info"] {
            let response = client.get(format!("{url}{path}")).send().unwrap();
            assert_eq!(response.status(), 200, "{path}");
        }
        // A second command reaches the window while the first waits, and
        // each request gets the answer to its own command.
        let second = exec(json!({"command": "status"}));
        let next = delivered(&mut receiver);
        assert!(matches!(
            held.request.command,
            ApiCommand::Screenshot { .. }
        ));
        assert!(matches!(next.request.command, ApiCommand::Status));
        next.request
            .reply
            .send(json!({"ok": true, "answer": "status"}))
            .unwrap();
        assert_eq!(second.join().unwrap()["answer"], "status");
        held.request
            .reply
            .send(json!({"ok": true, "answer": "screenshot"}))
            .unwrap();
        assert_eq!(first.join().unwrap()["answer"], "screenshot");
    }

    #[test]
    fn the_token_of_a_run_sends_what_its_extension_declares() {
        let _turn = one_server_at_a_time();
        let (mut receiver, handle) = start(Some(0)).unwrap();
        let url = format!("http://127.0.0.1:{}/exec", handle.port);
        handle.grants.insert(
            "run-token".into(),
            Grant {
                extension: "org.example.tool".into(),
                commands: Some(BTreeSet::from(["status".to_owned()])),
            },
        );
        let post = move |token: &str, body: Value| {
            reqwest::blocking::Client::new()
                .post(&url)
                .header("X-OPS-Token", token)
                .body(body.to_string())
                .send()
                .unwrap()
        };

        // A command the extension did not declare is refused before the
        // window sees it, and so is a token the server does not know.
        let refused = post("run-token", json!({"command": "export", "path": "/x.las"}));
        assert_eq!(refused.status(), 403);
        assert_eq!(
            refused.headers()["content-type"],
            "application/json; charset=utf-8"
        );
        assert_eq!(
            serde_json::from_str::<Value>(&refused.text().unwrap()).unwrap()["error"],
            "extension org.example.tool does not declare the command export in uses.commands of its extension.json"
        );
        assert_eq!(post("guess", json!({"command": "status"})).status(), 403);
        assert!(receiver.try_recv().is_err());

        // A declared command, and one every run may send, reach the window
        // on behalf of the extension.
        let post = std::sync::Arc::new(post);
        for body in [
            json!({"command": "status"}),
            json!({"command": "show_message", "text": "hi"}),
        ] {
            let sender = {
                let post = std::sync::Arc::clone(&post);
                thread::spawn(move || post("run-token", body).status())
            };
            let delivery = delivered(&mut receiver);
            assert_eq!(delivery.caller.as_deref(), Some("org.example.tool"));
            assert!(matches!(
                delivery.request.command,
                ApiCommand::Status | ApiCommand::ShowMessage { .. }
            ));
            delivery.request.reply.send(json!({"ok": true})).unwrap();
            assert_eq!(sender.join().unwrap(), 200);
        }

        // The token stops working when the run ends.
        handle.grants.remove("run-token");
        assert_eq!(
            post("run-token", json!({"command": "status"})).status(),
            403
        );
        let every = Grant {
            extension: "org.example.all".into(),
            commands: None,
        };
        assert!(every.allows("export"));
        assert!(Grant {
            commands: Some(BTreeSet::new()),
            ..every.clone()
        }
        .allows("job"));
    }
}
