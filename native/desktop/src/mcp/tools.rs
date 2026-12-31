//! The tools of the MCP server: one table with every tool, its arguments and
//! how it is carried out, mostly by sending the command API command of the
//! same name to a running window.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use super::schema::{
    boolean, choice, integer_in, list, number, number_from, number_in, number_or_null, numbers,
    object, optional, ordinal, path, pixel, positive, positive_up_to, required, text,
    validate_arguments, whole_numbers_as_integers, xyz, xyz_or_null, Argument,
};

/// Where tool calls go: the command API of a running window, and the
/// instances that can be chosen.
pub trait Link: Send {
    /// Send one command to the chosen instance and return its JSON answer.
    fn exec(&mut self, command: &Value) -> Result<Value, String>;
    /// The running instances and which one is chosen.
    fn list_instances(&mut self) -> Value;
    /// Choose the running instance with this process ID or port.
    fn select_instance(&mut self, pid: Option<u32>, port: Option<u16>) -> Result<Value, String>;
    /// Start a new window, optionally opening files, and choose it.
    fn start_instance(&mut self, files: &[PathBuf]) -> Result<Value, String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Sent as the command API command of the same name.
    Command,
    /// Sent like `Command`; answers with a `job_id` and accepts `wait_seconds`.
    Job,
    /// Sent as `screenshot`; answers with the image.
    Screenshot,
    WaitForJob,
    WaitUntilIdle,
    ListInstances,
    SelectInstance,
    StartInstance,
}

pub struct Tool {
    pub name: &'static str,
    pub kind: Kind,
    pub description: &'static str,
    pub schema: Value,
}

/// The tools that only read the state of the window.
pub const READ_ONLY: &[&str] = &[
    "status",
    "job",
    "list_camera_views",
    "list_drawings",
    "list_sheets",
    "list_faces",
    "list_photos",
    "registration_matrix",
    "list_extensions",
    "list_tabs",
    "list_panes",
    "context",
    "list_instances",
    "wait_for_job",
    "wait_until_idle",
];

/// The tools that may take away or overwrite work: layers, points, the
/// transform of a layer, views, drawings, sheets, viewports, annotations,
/// meshes, faces or photo colours, or a file at the destination they are
/// given; and those that install, start or stop the program of an
/// extension. Changes of settings, the camera and what is shown are not
/// counted, nor is the image screenshot writes when it is given a path.
pub const DESTRUCTIVE: &[&str] = &[
    "remove",
    "delete_selection",
    "thin",
    "reset_transform",
    "colour_from_photos",
    "clear_photo_colours",
    "update_camera_view",
    "delete_camera_view",
    "delete_annotation",
    "export_bcf",
    "save_project",
    "mesh",
    "export_mesh",
    "detect_faces",
    "export_faces",
    "clear_faces",
    "export",
    "export_recap",
    "export_section",
    "export_selection",
    "export_minus_selection",
    "export_drawing",
    "delete_drawing",
    "delete_sheet",
    "remove_viewport",
    "export_sheet_pdf",
    "export_drawing_file",
    "merge_visible",
    "add_panorama",
    "edit_photo",
    "delete_photo",
    "registration_export",
    "bag3d",
    "install_extension",
    "run_extension",
    "stop_extension",
];

/// The tools that reach beyond the window and its files: the 3D BAG
/// download over the internet, and the programs of extensions and of the
/// CAD viewer.
pub const OPEN_WORLD: &[&str] = &["bag3d", "run_extension", "open_in_cad_viewer"];

impl Tool {
    /// Whether the tool only reads the state of the window.
    pub fn read_only(&self) -> bool {
        READ_ONLY.contains(&self.name)
    }

    /// Whether the tool may take away or overwrite work; see `DESTRUCTIVE`.
    pub fn destructive(&self) -> bool {
        DESTRUCTIVE.contains(&self.name)
    }

    /// Whether calling the tool again with the same arguments changes
    /// nothing more: the tools that set a value or show something.
    pub fn idempotent(&self) -> bool {
        self.name.starts_with("set_") || self.name.starts_with("show_") || self.name == "camera"
    }

    /// Whether the tool reaches beyond the window and its files.
    pub fn open_world(&self) -> bool {
        OPEN_WORLD.contains(&self.name)
    }

    /// The tool as `tools/list` describes it. The destructive and idempotent
    /// hints are given only for tools that change something, as the
    /// protocol reads them only then.
    pub fn listing(&self) -> Value {
        let mut title = self.name.replace('_', " ");
        if let Some(first) = title.get(..1) {
            title = first.to_ascii_uppercase() + &title[1..];
        }
        let mut annotations = json!({
            "readOnlyHint": self.read_only(),
            "openWorldHint": self.open_world(),
        });
        if !self.read_only() {
            annotations["destructiveHint"] = Value::Bool(self.destructive());
            annotations["idempotentHint"] = Value::Bool(self.idempotent());
        }
        json!({
            "name": self.name,
            "title": title,
            "description": self.description,
            "inputSchema": self.schema,
            "annotations": annotations,
        })
    }
}

const SCENE: &str = "in scene coordinates, the units of the scans (normally metres)";
const LAYER: &str = "Zero-based layer index, as listed in status.result.clouds";
const WAIT_LIMIT: f64 = 3600.0;
const POLL_INTERVAL: Duration = Duration::from_millis(250);

fn tool(
    name: &'static str,
    kind: Kind,
    description: &'static str,
    mut arguments: Vec<Argument>,
) -> Tool {
    if kind == Kind::Job {
        arguments.push(optional(
            "wait_seconds",
            number_in(
                "Seconds to wait for the job to finish before answering, up to 3600; without it the answer comes at once with the job_id",
                0.0,
                WAIT_LIMIT,
            ),
        ));
    }
    Tool {
        name,
        kind,
        description,
        schema: object(arguments),
    }
}

/// A tool whose arguments are all optional but that needs one of them.
fn at_least_one(mut tool: Tool) -> Tool {
    tool.schema["minProperties"] = json!(1);
    tool
}

fn lock_arguments() -> Vec<Argument> {
    vec![
        optional(
            "name",
            text(
                "The saved view or the drawing by its name, any case; with a viewport, the sheet",
                1,
                128,
            ),
        ),
        optional(
            "kind",
            choice(
                "What the name is; without it a saved view of that name, else a drawing",
                &["view", "drawing", "viewport"],
            ),
        ),
        optional("sheet", sheet_name()),
        optional("viewport", viewport_name()),
    ]
}

fn sheet_name() -> Value {
    text("The sheet by its guid, number or name, any case, as list_sheets gives them; without it the sheet shown", 1, 128)
}

fn viewport_name() -> Value {
    json!({"type": ["integer", "string"], "description": "The viewport by its zero-based index on the sheet or its id, as list_sheets gives them"})
}

fn sheet_scale() -> Value {
    json!({"type": ["number", "string"], "description": "The scale of a drawing: the number after 1:, from 1 to 100000, or a text such as 1:50"})
}

/// The fields of a sheet that create_sheet and update_sheet set.
fn sheet_fields(named: bool) -> Vec<Argument> {
    let mut fields = Vec::new();
    if named {
        fields.push(optional("sheet", sheet_name()));
    }
    fields.extend([
        optional(
            "number",
            text("The number of the sheet, such as A-101", 0, 48),
        ),
        optional("name", text("The name of the sheet", 1, 96)),
        optional(
            "paper",
            choice("The paper", &["a4", "a3", "a2", "a1", "a0"]),
        ),
        optional(
            "orientation",
            choice("How the paper lies", &["landscape", "portrait"]),
        ),
        optional("project", text("The project in the title block", 0, 96)),
        optional(
            "date",
            text(
                "The date in the title block; a new sheet has the day it was made",
                0,
                48,
            ),
        ),
        optional(
            "drawn_by",
            text(
                "Who drew it, in the title block; a new sheet has the name of the user",
                0,
                96,
            ),
        ),
    ]);
    fields
}

fn yaw() -> Value {
    number_in(
        "Rotation of the camera around the vertical axis in radians, from -π to π",
        -PI,
        PI,
    )
}

fn heading() -> Value {
    number_in(
        "Heading in radians, from -π to π; 0 looks along +X and π/2 along +Y",
        -PI,
        PI,
    )
}

fn walk_pitch() -> Value {
    number_in(
        "Elevation of the viewing direction in radians, from -1.55 to 1.55; positive looks up",
        -1.55,
        1.55,
    )
}

/// The choices of a section drawing, which `export_drawing` and
/// `preview_drawing` share. Each one that is left out keeps what the Section
/// drawing block in Properties has. The limits are those the core checks, no
/// others: the command and the block accept what a tool call accepts.
fn drawing_choices() -> Vec<Argument> {
    let version_keys =
        pointcloud_core::DrawingVersion::ALL.map(pointcloud_core::DrawingVersion::key);
    vec![
        optional("view", choice("Face of the section box that is drawn: plan takes the slab under the top face, seen from above; front, back, left and right take the slab behind the face at Y min, Y max, X min and X max. Another view than the block has sets fill to on for plan and off for the others, unless fill is given", &pointcloud_core::DrawingView::ALL.map(pointcloud_core::DrawingView::key))),
        optional("thickness", number_in("Depth of the slab behind the cut plane in metres, from 0.005 to 5; it is kept within the box. The block starts at 0.10", pointcloud_core::MIN_SLAB_THICKNESS, pointcloud_core::MAX_SLAB_THICKNESS)),
        optional("units", choice("Unit of the drawing: mm (the block starts with it) or m. Scene units are taken as metres", &pointcloud_core::DrawingUnits::ALL.map(pointcloud_core::DrawingUnits::key))),
        optional("origin", choice("Zero of the drawing: model keeps model X and Y in a plan and model Z as height in a vertical view; box puts the lower left corner of the view at zero, which keeps the numbers small for survey coordinates", &pointcloud_core::DrawingOrigin::ALL.map(pointcloud_core::DrawingOrigin::key))),
        optional("fill", boolean("Whether the material the cut plane goes through is drawn as filled regions with outlines")),
        optional("straight_lines", boolean("Add editable straight CAD polylines on OPS-STRAIGHT-LINES, retaining the cut outlines and any fills")),
        optional("line_tolerance", number_in("Maximum deviation from the cut contours in metres; default 0.01", 0.0, 1.0)),
        optional("line_min_length", number_in("Preferred minimum segment length in metres; shorter edges remain when needed to preserve gaps or tolerance; default 0.10", 0.0, 10.0)),
        optional("square", boolean("Whether edges of the filled cut are turned onto the main direction where that moves neither end more than 30 mm")),
        optional("grid", number_from("Cell of the grid the filled cut is traced from, in metres, at least 0.005; the block starts at 0.02", pointcloud_core::MIN_CUT_GRID)),
        optional("max_wall_thickness", positive_up_to("Two scanned faces at most this far apart are filled as one wall, in metres, above 0 and at most 2; gaps up to this width are closed. The block starts at 0.50", pointcloud_core::MAX_WALL_THICKNESS)),
        optional("color", choice("Colour of the points: layer (the colour of their layer) or rgb (their scanned colour)", &pointcloud_core::PointColor::ALL.map(pointcloud_core::PointColor::key))),
        optional("point_layers", choice("Layers of the points: scan (one per scan file when several are drawn) or class (one per classification)", &pointcloud_core::PointLayers::ALL.map(pointcloud_core::PointLayers::key))),
        optional("max_points", integer_in("Most points in the drawing, from 1 to 400000; the block starts at 150000. When thinning leaves more, the point spacing doubles until they fit", 1, pointcloud_core::MAX_DRAWING_POINTS as u64)),
        optional("version", choice("File version of the DXF or DWG; the block starts with r2013", &version_keys)),
    ]
}

/// The settings of a closed mesh, which `mesh` with the mode `closed` and
/// `set_closed_mesh_settings` share. Each one that is left out keeps what
/// the options of a closed mesh in Mesh Pointcloud have. The limits are
/// those the core checks.
fn closed_mesh_settings() -> Vec<Argument> {
    vec![
        optional("voxel", number_or_null("Edge of a voxel in metres, from 0.005 to 0.5, or null for automatic: 0.02 for a region up to 20 m long, 0.03 up to 60 m and 0.05 beyond. Detail under about two voxels is lost; choose the voxel at least twice the spacing of the points. The options start with automatic", 0.005, 0.5)),
        optional("max_hole", number_in("Gaps in the points up to this wide are closed, in metres, from 0 (none) to 3.2 and never more than 32 voxels; wider ones, such as door and window openings, stay open. The options start at 0.25", 0.0, pointcloud_core::MAX_CLOSED_MESH_HOLE)),
        optional("simplify_mm", number_or_null("How far simplification may move the surface, in millimetres, from 0 (no simplification) to 1000, or null for automatic: 0.15 voxel, 3 mm at voxels of 0.02 m. The options start with automatic", 0.0, 1000.0)),
        optional("sample_percent", number_in("Share of the source points the surface is fitted to, in percent, from 0.01 to 100: the same points on every run, spread over the region. A smaller share is faster but can lose sparse detail, and one that leaves no point in the region fails the job. The options start at 100, every point", pointcloud_core::MIN_CLOSED_MESH_SAMPLE_PERCENT, 100.0)),
        optional("sides", choice("Which side a face looks at: automatic takes the scanner station that measured it where the scan knows its stations and the centre of the region elsewhere; centre turns every face to the centre of the region (the section box cut back to the points), which suits a room in its box; upward turns every face up, for data measured from above. The options start with automatic", &["automatic", "centre", "upward"])),
        optional("layers", choice("Which layers give their points: active (the active layer, as the options start) or visible (every layer whose points are shown and that reaches the section box when it is on, without layers of 3D BAG buildings). The mesh goes to the active layer either way", &["active", "visible"])),
    ]
}

/// The settings of a face detection, which `detect_faces` and
/// `set_face_settings` share. Each one that is left out keeps what the
/// options of the method faces in Mesh Pointcloud have. The limits are those
/// the options state; the core asks for values above zero only.
fn face_settings() -> Vec<Argument> {
    use crate::faces::{
        MAX_ANGLE, MAX_FACE_AREA, MAX_TOLERANCE, MIN_ANGLE, MIN_FACE_AREA, MIN_TOLERANCE,
    };
    vec![
        optional("distance_tolerance", number_in("How far a point may lie from the plane of its face, in metres, from 0.001 to 0.5; about three times the noise of the scan or more. The options start at 0.02 (20 mm) and show millimetres", MIN_TOLERANCE, MAX_TOLERANCE)),
        optional("angle_tolerance", number_in("How far the surface at a point may be turned from its face, in degrees, from 1 to 45. The options start at 10", MIN_ANGLE, MAX_ANGLE)),
        optional("min_area", number_in("Smaller faces are not reported, in square metres, from 0.01 to 10000. The options start at 0.25", MIN_FACE_AREA, MAX_FACE_AREA)),
        optional("cylinders", boolean("Whether round columns and pipes are looked for among the points no flat face took. The options start with true")),
        optional("layers", choice("Which layers give their points: active (the active layer, as the options start) or visible (every layer whose points are shown and that reaches the section box when it is on, without layers of 3D BAG buildings; the active layer has to be one of them). The faces are kept with the active layer either way", &["active", "visible"])),
        optional("color", choice("How the faces are coloured in the scene: face (one colour per face, by its class, as the options start) or deviation (the distance of the scan to each face: blue behind it, near white on it, red in front of it, full colour at the distance tolerance)", &["face", "deviation"])),
    ]
}

fn panorama_arguments(add: bool) -> Vec<Argument> {
    let mut arguments = vec![
        required("position", xyz("Source camera position [x,y,z]")),
        optional("name", text("Photo name", 1, 256)),
        optional("heading", number("Degrees clockwise from north")),
        optional("pitch", number("Pitch in degrees")),
        optional("roll", number("Roll in degrees")),
        optional("layer", ordinal("Layer index")),
    ];
    if add {
        arguments.push(required(
            "path",
            text("Absolute JPG/PNG panorama path", 1, 32768),
        ));
    } else {
        arguments.push(required("index", ordinal("Photo index")));
    }
    arguments
}

fn view_name() -> Value {
    text(
        "Name of a saved view of the active scan; letter case is ignored",
        1,
        64,
    )
}

const POINT_FILE: &str = "Absolute destination path; its extension (.ply, .xyz, .pts, .csv, .las, .laz or .e57) selects the format. The file is replaced atomically";
const LAS_FILE: &str = "Absolute destination path ending in .e57, .las or .laz; E57 retains stations and photos by default";
const OBJ_FILE: &str = "Absolute destination path ending in .obj";
const MESH_JOB_FILE: &str = "Absolute destination path. Required for terrain and surface, where it ends in .obj. For closed it may be left out: the mesh then only becomes the mesh of the active layer; with a path ending in .obj, .ply, .stl, .glb, .dxf, .dwg or .ifc in a folder that exists it is also written there, as the scene shows it";
const MESH_FILE: &str = "Absolute destination path; its extension selects the format: .obj (colours and normals), .ply (binary, double coordinates, colours and normals), .stl (binary, triangles only), .glb (binary glTF, Y up, vertex colours), .dxf or .dwg (editable MESH entities on layer OPS-MESH, metres; no ACIS solids) or .ifc (IFC4 building element proxy with a triangulated face set). The file is replaced atomically";
const FACES_FILE: &str = "Absolute destination path in a folder that exists; its extension selects the format: .json (every plane and cylinder with its parameters, outline, residuals and the edges between faces), .obj (the faces as triangles, one group per face), .dxf or .dwg (3D polyface meshes: flat faces on layers OPS-PLANES-FLOOR, -CEILING, -WALL and -SLOPED showing their outline and openings, cylinders on OPS-CYLINDERS with their axes as lines on OPS-CYLINDER-AXES; metres, scene coordinates; no ACIS solids) or .ifc (IFC4: every face an IfcBuildingElementProxy, a flat face as a polygonal face set with its openings, a cylinder seen from outside as an extruded circle along its axis, with property set OPS_ScanGeometry). The file is replaced atomically";
const DRAWING_FILE: &str = "Absolute destination path; its extension selects the format: .dxf or .dwg. The file is replaced atomically";
const BCF_FILE: &str = "Absolute destination path ending in .bcf";
const RD_BOX: &str = "The area [xmin, ymin, xmax, ymax] in RD New coordinates (EPSG:28992, metres): each side longer than 0 and at most 2000";

/// Every tool, in the order `tools/list` gives them. A new command API
/// command needs one entry here; `Kind::Command` and `Kind::Job` tools send
/// their arguments unchanged with `"command": name`.
fn table() -> Vec<Tool> {
    use Kind::*;
    vec![
        tool("status", Command, "Reports the state of the window: the open layers (index, path, point counts, bounds, visibility, transform, stations), classification codes found in the open layers’ source previews (sampled_classes), running imports and tasks with their progress, the active layer, the orbit camera (yaw and pitch in radians, zoom, pan in pixels), the viewport size in pixels, the walking camera, the section box, the Section drawing tool (drawing: its settings, a running job, the last result, whether a preview is shown), the Closed mesh tool (closed_mesh: its settings, a running job, the last result), a texture export under way (texture_export), the Detect faces tool (faces: its settings, a running job, the last job, export_pending and result, the faces of the active layer in figures; clouds[].faces has those figures per layer, or null), the photos of the files and the one that is entered (photos), selection and measurement, saved views and annotations, display settings, whether the File view covers the model (file_view), the Pointcloud to Drawing wizard (mesh_to_plans: whether it is shown as card or strip, its step and the status of every step), the card of Mesh Pointcloud (mesh_wizard: whether it is shown, its step and method, the method whose job runs and what the methods work on), the runs of extensions with their progress and the dialog about an install (extensions) and the status line.", vec![]),
        tool("job", Command, "Reads a background job by the job_id that an export, export_drawing, preview_drawing, select_world, pick_screen, mesh, export_mesh, detect_faces, export_faces, colour_from_photos, merge_visible, bag3d or choose_path returned, or that status.result.mesh_to_plans.job names: its state is running (with progress where known), complete (with its result), failed (with an error) or cancelled. The newest 32 jobs stay readable.", vec![
            required("id", text("The job_id", 1, 64)),
        ]),
        tool("wait_for_job", WaitForJob, "Waits until a background job is no longer running and returns it, polling it four times a second. Answers with timed_out: true and the running job when the time is up.", vec![
            required("id", text("The job_id", 1, 64)),
            optional("timeout_seconds", number_in("Longest wait in seconds, default 60", 0.0, WAIT_LIMIT)),
        ]),
        tool("wait_until_idle", WaitUntilIdle, "Waits until the window has no work under way: no imports, LAS/LAZ preview reads, octree builds, selections, thinning, scaling, meshing, mesh export, texture export, face detection, faces export, section drawing or its preview, a drawing file being read, a sheet being written as PDF, a drawing being written as DXF or DWG, steps of Pointcloud to Drawing, colouring points from photos, merging, 3D BAG download, station photos, the photos of a file being listed or decoded, view snapshots, the fill of the cut of a mesh by the section box or point loading for the camera. Call it after open, after changing the camera before a screenshot, and before export_bcf. Answers with idle: false and what is still busy when the time is up.", vec![
            optional("timeout_seconds", number_in("Longest wait in seconds, default 60", 0.0, WAIT_LIMIT)),
        ]),
        tool("screenshot", Screenshot, "Captures the 3D viewport (the scene without ribbon and panels) as a PNG image and returns it, after waiting up to 4 seconds for the points of the current camera to load and the fill of the cut of a mesh to be made; while the Drawing view is shown it captures the drawing instead, and the answer says which in view (model or drawing). The text part gives the width and height in pixels. Fails while the window is minimised, and while the File view, Settings, the card of the Pointcloud to Drawing wizard or the card of Mesh Pointcloud covers the viewport; file_view with open false returns to the model, mesh_to_plans_view with minimized true leaves the wizard as a strip that is not captured, and mesh_wizard with open false takes the card away.", vec![
            optional("path", path("Absolute path ending in .png where the image is also written")),
            optional("max_edge", integer_in("Longest edge of the image in pixels, from 16 to 8192; default 1920. A larger viewport is scaled down", 16, 8192)),
            optional("window", boolean("true for the whole window as the application draws it, with ribbon, panels and status bar, also while the File view, Settings, the Pointcloud to Drawing wizard or the card of Mesh Pointcloud covers the model; view is then window")),
        ]),
        tool("open", Command, "Opens in the window a point cloud or mesh file (LAS, LAZ, E57, PLY, PCD, PTX, XYZ, ASC, TXT, CSV, PTS, OBJ, OFF, STL, GLB or DXF), every supported file directly inside a folder, or the scans a scan project file (.rcp) lists. An .ifcx project answers with a job_id instead: use wait_for_job, then wait_until_idle; it takes the place of the scans that are open and is refused while they have changes that are not saved. For the rest, answers once the folder or project file has been read, with the accepted files, missing and already open scans and the import ids; loading continues in the background, so call wait_until_idle before using the new layers.", vec![
            required("path", path("Absolute path of a file, folder, scan project file or .ifcx project")),
        ]),
        tool("save_project", Job, "Saves the open scans with their saved views, drawings, sheets, section box and measurement as one IFCX project. The points stay in the scan files, which must lie in or below the folder of the project. Without a path it saves the open project; with one it makes a new file and never replaces another. What other software keeps in the file stays.", vec![
            optional("path", path("Absolute destination path ending in .ifcx; without it the open project is saved")),
        ]),
        tool("cancel_import", Command, "Cancels a running full-stream import; no partial layer is added.", vec![
            required("id", ordinal("Import id from the answer of open or from status.result.imports")),
        ]),
        tool("remove", Command, "Removes a layer from the project.", vec![
            required("index", ordinal(LAYER)),
        ]),
        tool("set_active", Command, "Makes a layer the active one. Saved views, exports, transforms, thinning, indexing and meshing act on the active layer.", vec![
            required("index", ordinal(LAYER)),
        ]),
        tool("set_visible", Command, "Shows or hides the points of a layer.", vec![
            required("index", ordinal(LAYER)),
            required("visible", boolean("Whether the layer is shown")),
        ]),
        tool("camera", Command, "Turns the orbit camera to a standard viewing direction.", vec![
            required("preset", choice("Viewing direction", &["top", "bottom", "front", "back", "left", "right", "isometric"])),
        ]),
        tool("set_camera", Command, "Sets the orbit camera exactly. Values outside the ranges are rejected without changing the view.", vec![
            required("yaw", yaw()),
            required("pitch", number_in("Elevation of the camera in radians, from -1.56 to 1.56; positive looks down on the model from above", -1.56, 1.56)),
            required("zoom", number_in("Viewing distance relative to the whole model: 1 frames the complete model and smaller values come closer (0.1 magnifies ten times); from 0.000001 to 10000", 0.000_001, 10_000.0)),
            required("pan", pixel("Shift of the picture [x, y] in screen pixels")),
            optional("orbit_point", xyz_or_null("Point [x, y, z] in scene coordinates that the camera turns about from now on, or null to turn about the centre of the model again; left out keeps the current orbit point (status.result.camera.orbit_point)")),
        ]),
        tool("orbit", Command, "Turns the orbit camera by these angles, as a left drag in the scene does: about the orbit point while it is in view, which keeps its place on screen, otherwise about the centre of the model.", vec![
            required("yaw", number_in("Turn about the vertical in radians, from -2π to 2π", -2.0 * PI, 2.0 * PI)),
            required("pitch", number_in("Change of elevation in radians, from -π to π; the elevation stays within ±1.56", -PI, PI)),
        ]),
        tool("pick_orbit_point", Command, "Makes the drawn point nearest to the camera within 8 pixels of a viewport pixel the orbit point, as a double click in the scene does; with no point there the camera turns about the centre of the model again. Answers with orbit_point, the point or null.", vec![
            required("pointer", pixel("Viewport pixel [x, y] from the top-left corner")),
        ]),
        tool("zoom_all", Command, "Fits the complete model in the viewport at the default isometric direction, like the F key.", vec![]),
        tool("fit_scan_poses", Command, "Frames the visible scan positions together with the point cloud, as Frame stations under the view cube does; switches scan positions on. Requires visible stations.", vec![]),
        tool("set_scan_poses_visible", Command, "Shows or hides the scan position markers in the 3D viewport, as Scan positions under the view cube does.", vec![
            required("visible", boolean("Whether scan position markers are shown")),
        ]),
        tool("open_panorama", Command, "Stands in a scanner station of a layer and shows the photos taken there (E57 scans with station images); status.result.walk reports the view.", vec![
            required("index", ordinal(LAYER)),
            required("station", ordinal("Zero-based station number within that layer")),
        ]),
        tool("set_panorama", Command, "Turns the walking camera while it stands in a station or walks.", vec![
            required("yaw", heading()),
            required("pitch", walk_pitch()),
            required("field_of_view", number_in("Horizontal field of view in radians, from 0.35 to 2.1", 0.35, 2.1)),
        ]),
        tool("walk", Command, "Places the walking (first-person) camera at a position, looking along a heading; inside a station ball it shows that station's photos.", vec![
            required("eye", xyz("Camera position [x, y, z] in scene coordinates, the units of the scans (normally metres)")),
            required("yaw", heading()),
            required("pitch", walk_pitch()),
        ]),
        tool("close_panorama", Command, "Leaves the walking camera and returns to the orbit view. While a photo is entered it leaves the photo and puts the camera back where it was before the first photo was entered, into the station panorama it stood in then.", vec![]),
        tool("list_photos", Command, "Lists the photos of a layer that stand on their own, apart from the photos of scanner stations: panoramas and photos taken along a path (E57). Each has its index, kind (pinhole, spherical or cylindrical), name, width and height in pixels, position and viewing direction in scene coordinates, and station when the file names one; the answer also gives the coordinate_system the file states. The photos are in the order of the file, which is the order of the path.", vec![
            optional("layer", ordinal("Zero-based layer index; without it the active layer when it has photos, else the first layer with photos")),
        ]),
        tool("enter_photo", Command, "Stands where a photo was taken and lays the photo over the points: a panorama is looked around like a station panorama, a pinhole photo is first seen from its own camera with its field of view. Measuring and picking work on the points under the photo. status.result.photos.view reports the photo, with shown true once it is decoded and failed true when it cannot be; close_panorama returns.", vec![
            required("index", ordinal("Zero-based photo number, as list_photos gives it")),
            optional("layer", ordinal("Zero-based layer index; without it the active layer when it has photos, else the first layer with photos")),
        ]),
        tool("add_panorama", Command, "Adds a JPG or PNG 2:1 equirectangular panorama to a scan. Camera position is in source coordinates, heading in degrees clockwise from north, pitch and roll in degrees. Edits are non-destructive, persistent, undoable and included in E57 exports.", panorama_arguments(true)),
        tool("edit_photo", Command, "Changes the name, position and orientation of an existing photo, with Undo and persistent E57 export.", panorama_arguments(false)),
        tool("delete_photo", Command, "Removes a photo from the layer and subsequent E57 exports; undo_delete restores it.", vec![required("index",ordinal("Photo index")),optional("layer",ordinal("Layer index"))]),
        tool("registration_setup", Command, "Chooses two open scans and clears their corresponding point pairs.", vec![required("fixed",ordinal("Reference scan layer")),required("moving",ordinal("Moving scan layer"))]),
        tool("registration_pair", Command, "Adds one corresponding reference/moving point pair in scene coordinates.", vec![required("fixed",xyz("Reference point")),required("moving",xyz("Corresponding moving point"))]),
        tool("registration_fit", Command, "Fits the coarse rigid alignment from at least three non-collinear point pairs and reports per-pair residuals.",vec![]),
        tool("registration_refine", Job, "Refines the selected scans with bounded point-to-plane ICP in the section box when enabled; returns RMS/p95 and opens a deviation-coloured preview when running in the window.",vec![]),
        tool("registration_export", Job, "Applies the registration to the full moving scan, or merges it with the reference; writes E57 retaining stations and photos plus a reusable registration JSON.",vec![required("path",text("Absolute .e57 output path",1,32768)),optional("merge",boolean("Include reference scan (default false)")),optional("keep_stations_photos",boolean("Keep stations and photos in E57 (default true)"))]),
        tool("registration_set_matrix",Command,"Loads a previously saved rigid registration for the selected moving scan.",vec![required("transform",json!({"description":"Rigid registration with a 3x3 rotation, translation and positive uniform scale","type":"object","required":["rotation","translation","scale"],"properties":{"rotation":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}}},"translation":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},"scale":{"type":"number","exclusiveMinimum":0}},"additionalProperties":false}))]),
        tool("registration_matrix", Command, "Reports the current registration matrix, point pairs, residuals and ICP state.",vec![]),
        tool("cancel_registration", Command, "Cancels the active registration or registered export.",vec![]),
        tool("photo_blend", Command, "Sets how much of the entered photo covers the points, as the Photo slider does: 0 shows the points only, 1 the photo only. It stays for later photos.", vec![
            required("value", number_in("From 0 to 1", 0.0, 1.0)),
        ]),
        tool("set_photo_compare", Command, "Shows the active E57 photo beside a live 3D model pane with its own camera controls, or returns to one viewport. Measuring and picking remain active in the photo pane. Requires an entered photo when enabled.", vec![
            required("enabled", boolean("true for side-by-side comparison")),
        ]),
        tool("set_photo_split", Command, "Sets the model pane's share of the width or height while comparing an E57 photo with 3D. Set vertical true to stack the model above the photo, or false to place them side by side. Omit vertical to retain the current orientation. The divider can also be dragged in the GUI.", vec![
            required("ratio", number_in("From 0.25 to 0.75", 0.25, 0.75)),
            optional("vertical", boolean("true to stack model above photo; false for side by side")),
        ]),
        tool("next_photo", Command, "Enters the next photo along the path of the entered photo, as Page Down does; fails at the last photo.", vec![]),
        tool("previous_photo", Command, "Enters the previous photo along the path of the entered photo, as Page Up does; fails at the first photo.", vec![]),
        tool("colour_from_photos", Job, "Gives the points of a layer the colours its photos see them with (E57 panoramas, photos along a path and the photos of scanner stations): the remaining points inside the section box and class filters, or all of them without a section box. A photo colours a point when no point of the layer lies in front of it, within max_distance of the photo; with blend (the default) every photo that sees a point adds to its colour, weighted strongly to the nearest, otherwise the nearest alone, a pinhole photo preferring its middle over its edges. The colours replace those of the file in the viewport and in exports, as one edit that undo_delete takes back (Undo keeps at most 1 GiB of earlier photo colours and lets go of the oldest edits beyond that); color_mode becomes RGB. Answers with a job_id; the running job reports its stage (loading, reading, photos), part and parts, completed and total; the complete job reports points, coloured, unseen and unseen_share, photos (in reach), photos_used, photos_failed, seconds with times per stage, and compared: against the colours the points had, per channel R G B, mean_difference (photo minus stored), mean_abs_difference and median_abs_difference, or null when they had none.", vec![
            optional("layer", ordinal("Zero-based layer index; without it the active layer when it has photos, else the first layer with photos")),
            optional("max_distance", number_in("Largest distance from a photo to a point it colours, in metres, from 0.5 to 500; default 20", 0.5, 500.0)),
            optional("blend", boolean("Blend every photo that sees a point, weighted to the nearest (default true), or take the nearest alone")),
        ]),
        tool("cancel_colour_from_photos", Command, "Cancels the running colouring from photos; the colours stay as they were.", vec![]),
        tool("clear_photo_colours", Command, "Takes the photo colours of a layer away, as Remove photo colours in Properties does; undo_delete brings them back.", vec![
            optional("layer", ordinal("Zero-based layer index; without it the active layer")),
        ]),
        tool("list_camera_views", Command, "Lists the saved views of the active scan with their camera, section box, colour mode and annotations, and the name of the active view.", vec![]),
        tool("save_camera_view", Command, "Saves what the 3D viewport shows of the active scan (camera, the section box while it is on, colour mode) as a view and makes it the active view, showing the 3D scene when a drawing or the File view was in front. A snapshot image follows shortly after; wait_until_idle waits for it.", vec![
            optional("name", text("Name of the new view, unique within the scan; without it the first free \"View N\" is used", 1, 64)),
        ]),
        tool("update_camera_view", Command, "Overwrites a saved view with what the 3D viewport shows now, keeping its name, identifier and annotations, and makes it the active view, showing the 3D scene when a drawing or the File view was in front.", vec![
            required("name", view_name()),
        ]),
        tool("rename_camera_view", Command, "Renames a saved view of the active scan.", vec![
            required("name", view_name()),
            required("new_name", text("New name, unique within the scan", 1, 64)),
        ]),
        tool("restore_camera_view", Command, "Shows a saved view again (camera, its section box or the box switched off when it has none, colour mode) in the 3D scene and makes it the active view with its annotations.", vec![
            required("name", view_name()),
        ]),
        tool("delete_camera_view", Command, "Deletes a saved view of the active scan with its snapshot.", vec![
            required("name", view_name()),
        ]),
        tool("add_note", Command, "Adds a note at a position to the active view; when no view is active the current view is first saved as \"View N\". Returns the annotations of the view.", vec![
            required("point", xyz("Position [x, y, z] of the note in scene coordinates, the units of the scans (normally metres)")),
            required("text", text("Text of the note", 1, 240)),
        ]),
        tool("add_line", Command, "Adds a line, drawn as an arrow from `from` to `to`, to the active view. Returns the annotations of the view.", vec![
            required("from", xyz("Start [x, y, z] in scene coordinates")),
            required("to", xyz("End [x, y, z] in scene coordinates")),
        ]),
        at_least_one(tool("delete_annotation", Command, "Removes an annotation: of the active view by its index, or of a drawing or of the paper of a sheet by its id as annotate_drawing and annotate_sheet give it, from the drawing or sheet named or from the one that holds it.", vec![
            optional("index", ordinal("Zero-based place in the active view's annotations")),
            optional("id", text("The id of an annotation of a drawing or a sheet", 1, 64)),
            optional("drawing", text("The drawing that holds it, by its name", 1, 96)),
            optional("sheet", sheet_name()),
        ])),
        tool("set_annotation_tool", Command, "Chooses the note or line tool of the viewport, or leaves it; a half-placed annotation is dropped.", vec![
            optional("tool", json!({"type": ["string", "null"], "enum": ["note", "line", null], "description": "note, line, or null (or absent) to leave the tool"})),
        ]),
        tool("annotate_screen", Command, "Clicks at a viewport pixel with the active annotation tool: the exact source point there becomes the point of a note (then call submit_note) or the start or end of a line. Answers when the search has started; wait_until_idle, then status.result.views.placing shows the picked point.", vec![
            required("pointer", pixel("Viewport pixel [x, y] from the top-left corner of the viewport")),
        ]),
        tool("submit_note", Command, "Gives the note that waits for its text that text and adds it to the active view.", vec![
            required("text", text("Text of the note", 1, 240)),
        ]),
        tool("export_bcf", Command, "Writes all saved views of the active scan with their snapshots and annotations as one BCF 2.1 file. Call wait_until_idle first so the newest snapshots are included.", vec![
            required("path", path(BCF_FILE)),
        ]),
        tool("set_theme", Command, "Chooses and keeps the colour theme of the window.", vec![
            required("theme", choice("light (Light), forge (Forge (dark)), openaec (OpenAEC (dark)), blueprint (Blueprint) or contrast (High contrast); night is the same as openaec, which is what status.result.theme reports for it", &["forge", "light", "night", "blueprint", "contrast", "openaec"])),
        ]),
        tool("set_language", Command, "Sets the language of the user interface and keeps it for later sessions.", vec![
            required("language", choice("auto for the language of the system when there is a translation for it, en for English, or the code of a translation such as nl for Dutch; status.result.language reports the choice", &crate::i18n::Language::keys())),
        ]),
        tool("set_ribbon_tab", Command, "Shows the sole Start ribbon; legacy view opens the controls beneath the view cube. status.result.view_controls_open reports that dropdown.", vec![
            required("tab", choice("start, or view to open the view-cube controls", &["start", "view"])),
        ]),
        tool("set_color", Command, "Chooses how points are coloured.", vec![
            required("mode", choice("Colour source", &["rgb", "elevation", "intensity", "classification"])),
        ]),
        tool("set_class_visible", Command, "Shows or hides one classification code in the viewport and in exact selections.", vec![
            required("code", integer_in("Classification code, from 0 to 255 (2 is ground, 6 building)", 0, 255)),
            required("visible", boolean("Whether points of this class are shown")),
        ]),
        tool("set_point_size", Command, "Sets the size of the drawn points.", vec![
            required("size", number_in("Radius of a point on screen in pixels, from 0.1 to 20", 0.1, 20.0)),
        ]),
        tool("set_eye_dome", Command, "Switches the depth-based eye-dome shading on or off.", vec![
            required("enabled", boolean("Whether eye-dome shading is on")),
        ]),
        tool("set_eye_dome_strength", Command, "Sets the strength of the eye-dome shading.", vec![
            required("strength", number_in("Strength from 0 to 5; 1 is the default", 0.0, 5.0)),
        ]),
        tool("set_budget", Command, "Sets how many points the viewport draws at most.", vec![
            required("points", integer_in("Maximum number of points to display", u64::from(crate::MIN_POINT_BUDGET), u64::from(crate::MAX_POINT_BUDGET))),
        ]),
        tool("set_section", Command, "Switches on a section box that clips the view, exports, selections and drawings. Without rotation it is an axis-aligned box inside the model bounds; with rotation it is the box min..max turned that many degrees about the vertical through its centre, so that it can follow walls at an angle to the axes. status.result.section reports min, max and rotation.", vec![
            required("min", xyz("Lowest corner [x, y, z] in scene coordinates, before the turn")),
            required("max", xyz("Highest corner [x, y, z] in scene coordinates, before the turn")),
            optional("rotation", number_in("Degrees counter-clockwise seen from above, about the vertical through the centre of the box; 0 or absent for a box along the axes", -3_600.0, 3_600.0)),
        ]),
        tool("clear_section", Command, "Switches the section box off.", vec![]),
        at_least_one(tool("set_section_fill", Command, "Chooses how the cut of a mesh by the section box is filled: where a wall, floor or ceiling has two opposite faces no farther apart than max_thickness, the material between them is closed with a cap of one colour on the faces of the box. A single surface, such as a facade scanned from one side, a loose sheet or the open edge of a mesh, gets no cap. What is left out is kept; the setting is kept for later sessions and status.result.section_fill reports it.", vec![
            optional("fill_cut", boolean("Whether the cut is filled; on by default")),
            optional("color", text("Colour of the caps as #rrggbb; #585858 by default", 6, 64)),
            optional("max_thickness", number_in("Maximum wall thickness: the largest distance between two opposite faces that is filled, in metres, from 0.01 to 2; 0.5 by default", 0.01, 2.0)),
        ])),
        tool("align_section_to_walls", Command, "Turns the section box along the main direction of the walls inside it, found in the middle half of its height; the box turns at most 45 degrees and keeps its size and centre. Answers when the search has started; wait_until_idle, then status.result.section.rotation holds the turn and status.result.status says what was found.", vec![]),
        tool("select_world", Job, "Selects every exact source point inside an inclusive box across the visible layers, honouring class filters, the section box and deleted points. Answers with a job_id; the job reports the number of points.", vec![
            required("min", xyz("Lowest corner [x, y, z] in scene coordinates")),
            required("max", xyz("Highest corner [x, y, z] in scene coordinates")),
        ]),
        tool("pick_screen", Job, "Picks the source point nearest a viewport pixel, first among the drawn points and then in the full source. Answers with a job_id; the complete job gives the point's source ordinal, XYZ, colour, intensity and classification, or zero points on a miss.", vec![
            required("pointer", pixel("Viewport pixel [x, y] from the top-left corner; status.result.viewport_size gives the size")),
            optional("radius", number_in("Search radius in pixels, from 1 to 64; default 8", 1.0, 64.0)),
        ]),
        tool("cancel_selection", Command, "Stops a running box selection or point pick; no partial selection is kept.", vec![]),
        tool("clear_selection", Command, "Clears the point selection.", vec![]),
        tool("measure", Command, "Sets a finished distance (polyline) or area (closed polygon) measurement through points and returns its values: segment lengths, length, horizontal length and height difference, or area, plan area and perimeter, in scene units.", vec![
            required("mode", choice("distance or area", &["distance", "area"])),
            required("points", list(&format!("Points [x, y, z] {SCENE}: 2 to 256 for a distance, 3 to 256 for an area"), xyz("Point [x, y, z]"), 2, 256)),
        ]),
        tool("clear_measure", Command, "Removes the measurement.", vec![]),
        tool("zoom_selection", Command, "Frames the selected points in the viewport without changing the section box; the camera follows once status.result.selection_bounds_pending is false.", vec![]),
        tool("delete_selection", Command, "Hides the selected points; the source file is not changed and undo_delete restores them.", vec![]),
        tool("undo_delete", Command, "Takes back the latest edit: restores the latest deleted or thinned points, or gives a layer back the colours it had before its latest colouring from photos or removal of its photo colours.", vec![]),
        tool("redo_delete", Command, "Does again what undo_delete took back.", vec![]),
        tool("thin", Command, "Keeps an exact percentage of the active layer's remaining points, in the background (status.result.thin_pending); undo_delete restores them.", vec![
            required("percent", integer_in("Percentage of the points to keep, from 1 to 100", 1, 100)),
        ]),
        tool("translate", Command, "Moves the active layer by an offset.", vec![
            required("offset", xyz("Offset [dx, dy, dz] in scene units")),
        ]),
        tool("scale", Command, "Scales the active layer around the exact centroid of its remaining points; large sources run in the background (status.result.scale).", vec![
            required("factors", xyz("Scale factors [x, y, z]")),
        ]),
        tool("cancel_scale", Command, "Cancels a running scale.", vec![]),
        tool("reset_transform", Command, "Puts the active layer back at its source coordinates.", vec![]),
        tool("build_index", Command, "Starts building the disk octree of the active unindexed layer, or queues it ahead of the automatic builds while as many builds run as the computer takes at once; status.result.index lists the running and waiting builds.", vec![]),
        tool("cancel_index", Command, "Cancels every running octree build and empties the queue.", vec![]),
        tool("set_auto_index", Command, "Switches the automatic indexing of large clouds on or off.", vec![
            required("enabled", boolean("Whether large clouds are indexed automatically")),
        ]),
        tool("set_surface_settings", Command, "Sets the settings of the 3D surface, the options of that method in Mesh Pointcloud, which mesh with the mode surface uses. A field that is left out keeps its value; the fields are checked together with the others, and when one is refused none changes. Answers with the settings.", vec![
            optional("max_vertices", integer_in("Most vertices, from 3 to 1000000. The options start at 50000", *pointcloud_core::SURFACE_MESH_VERTICES.start() as u64, *pointcloud_core::SURFACE_MESH_VERTICES.end() as u64)),
            optional("neighbors", integer_in("Neighbours per vertex, from 3 to 32. The options start at 12", *pointcloud_core::SURFACE_MESH_NEIGHBORS.start() as u64, *pointcloud_core::SURFACE_MESH_NEIGHBORS.end() as u64)),
            optional("edge_factor", positive("Longest edge relative to the typical point spacing. The options start at 4")),
            optional("mesh_size", number_from("Width of a voxel in the units of the scan within which one point is kept before the vertices are thinned, so that no two vertices lie much closer together, from 0. The options start at 0, which leaves the spacing to max_vertices", 0.0)),
        ]),
        tool("mesh", Job, "Makes a mesh from the remaining points inside the section box and class filters and gives it to the active layer, where it takes the place of the mesh that layer had. terrain (2.5D, from the lowest points seen from above) and surface (3D, from a sample; not watertight) take the active layer and write an OBJ file. closed makes a surface without overlaps that is closed wherever the scan has points or a gap narrower than max_hole: it takes the active layer or every visible one, needs an index for a layer of more than 5,000,000 points, and stops when the result would exceed 4,000,000 vertices or 8,000,000 triangles; put the section box around one room or a few. Answers with a job_id. The complete job reports the vertices and triangles, the open edges (edges with one triangle: rims and holes) and the connected parts (components); for closed also the mean, 95th percentile and largest distance between points and mesh in metres (deviation_mean, deviation_p95, deviation_max), the voxel used, where the sides came from (sides: stations, mixed or fallback), the surface elements without a station and those whose side nothing told (surfels_without_station, surfels_undecided), and advice when those figures call for it.", {
            let mut arguments = vec![
                required("mode", choice("terrain, surface or closed", &["terrain", "surface", "closed"])),
                optional("path", path(MESH_JOB_FILE)),
            ];
            arguments.extend(closed_mesh_settings());
            arguments
        }),
        tool("set_closed_mesh_settings", Command, "Sets the settings of a closed mesh, the options of that method in Mesh Pointcloud, which mesh with the mode closed and the Run button of the card use. The fields given are checked together: when one is refused, none changes. Answers with the settings as status.result.closed_mesh.settings reports them.", closed_mesh_settings()),
        tool("cancel_mesh", Command, "Cancels the running mesh job; a cancelled job leaves the mesh of the layer and an existing file as they were.", vec![]),
        tool("export_mesh", Job, "Saves the mesh the active layer holds (a terrain mesh, a 3D surface, a closed mesh, an opened mesh file or downloaded 3D BAG buildings; status.result.clouds[].mesh is null for a layer without one) as OBJ, PLY, STL, GLB, DXF, DWG or IFC, moved and scaled as in the scene. Answers with a job_id; the complete job reports the format, vertices and triangles. An STL file holds 32-bit floats: a mesh farther than 2,048 m from zero on an axis is written relative to a whole-metre origin, which the job reports as origin and the file header names; other programs show such a file near zero.", vec![
            required("path", path(MESH_FILE)),
        ]),
        tool("texture_mesh", Job, "Writes a new textured OBJ, MTL and bounded PNG pages. source defaults to point_colours; photographs directly projects calibrated E57 and added photographs onto visible mesh faces, rejecting back-facing and occluded observations and falling back to measured point colours with distance, normal and colour-outlier filtering. Source-cloud depth also rejects measured foreground occluders outside the mesh. Sampling uses at most 262144 indexed points and reports sampling limits. Missing measurements remain neutral grey and are counted separately. The job reports coverage, source photo indices, pages and resolution-limited triangles.", vec![
            optional("source", json!({"type":"string","enum":["point_colours","photographs"],"description":"Measured appearance source; default point_colours"})),
            required("path", path("Absolute new .obj destination")),
            optional("texel_size", number_in("Target metres per texture pixel; default 0.02", 0.0001, 100.0)),
            optional("max_resolution", integer_in("Maximum atlas page width and height; 256 to 4096, default 4096", 256, 4096)),
        ]),
        tool("cancel_texture_mesh", Command, "Cancels the running texture atlas export before publication and removes staged files. If publication already completed, preserves the saved OBJ, MTL and atlas pages and only skips preview preparation.", vec![]),
        tool("set_texture_preview", Command, "Shows a layer's baked UV texture or its normal geometry/point colours. The preview uses the exact exported UV charts; very large atlases use bounded overview images, while exported PNG files retain full resolution. Fails when no texture has been baked for that layer.", vec![
            optional("layer", integer_in("Layer index; active layer when omitted",0,u32::MAX as u64)),
            required("visible",boolean("Show the baked texture")),
        ]),
        tool("set_face_settings", Command, "Sets the settings of a face detection, the options of the method faces in Mesh Pointcloud, which detect_faces and the Run button of the card use, and the colouring of the faces that are shown. The fields given are checked together: when one is refused, none changes. Answers with the settings as status.result.faces.settings reports them.", face_settings()),
        tool("detect_faces", Job, "Finds the flat faces (floors, ceilings, walls and sloped planes) and the round columns and pipes in the remaining points inside the section box and class filters, of the active layer or of every visible one, and keeps them with the active layer as a layer of its own beside its mesh; faces that layer had are replaced. Put the section box around one room or a few: a region too large for 1,500,000 working voxels of 30 mm is searched with larger voxels, and narrow faces and faces close together are lost. Answers with a job_id; the running job reports its stage (stations, loading, reading, segmenting, measuring, outlining, meshing), the complete job the faces per type (floors, ceilings, walls, sloped, cylinders), the edges, the voxel used and whether it was coarse, the points read and on a face, and the seconds. The faces follow a later translate or scale of the layer; they are marked stale (status.result.clouds[].faces.stale: points, index, scan or moved) when points of a layer that took part are deleted, restored or thinned, when the index such a layer was read through is replaced, when one is removed, or when one of several layers that took part is translated or scaled.", face_settings()),
        tool("cancel_detect_faces", Command, "Cancels the running face detection; the step under way ends first, and faces the layer had are left as they were.", vec![]),
        tool("list_faces", Command, "Lists the faces detected in the active layer, in scene coordinates and metres, planes first and then cylinders, each largest first: for a plane its id, class (floor, ceiling, wall or sloped, by the direction of its normal alone), normal, a point, the offset d of normal . x = d, area, covered_area and coverage, and residual (points, inliers, rms, mean, mean_abs, p95, max); for a cylinder its axis_start, axis_end, radius, diameter, length, arc_degrees and residual. Also the settings and voxel of the detection, the selected face and whether the faces are stale.", vec![
            optional("boundaries", boolean("Whether every plane comes with its outline (boundary: per connected part an outer ring and the rings of its openings, as [x, y, z] corners) and the answer with the edges between faces; default false")),
        ]),
        tool("select_face", Command, "Highlights one face of the active layer in the viewport and in the list of Detected faces in Properties, by its id from list_faces, or takes the highlight off. Answers with that face, outline included.", vec![
            optional("id", json!({"type": ["integer", "null"], "minimum": 1, "description": "Number of the face; null or absent for none"})),
        ]),
        tool("export_faces", Job, "Saves the faces detected in the active layer in scene coordinates, as they stand after a move or scale of the layer: as JSON with the parameters of every plane and cylinder, the outlines, the residuals, the edges and the settings (the file names only the file name of the scan, not its folder), as OBJ with one group per face, as DXF or DWG with 3D polyface meshes per layer, or as IFC4 with a building element proxy per face. Answers with a job_id; the complete job reports the format, the planes, cylinders and edges written, the file size and whether the faces were stale.", vec![
            required("path", path(FACES_FILE)),
        ]),
        tool("clear_faces", Command, "Removes the faces detected in the active layer; answers with cleared false when it had none.", vec![]),
        tool("export", Job, "Exports the full active layer from its source, without deleted points. Answers with a job_id; the job reports the point count.", vec![
            required("path", path(POINT_FILE)),
            optional("expected_source", path("Mounted source path expected to be active, as shown by status. A mismatch rejects the save before creating a job.")),
        ]),
        tool("export_section", Job, "Exports the points of the active layer inside the section box, without deleted points. Answers with a job_id.", vec![
            required("path", path(POINT_FILE)),
        ]),
        tool("export_selection", Job, "Exports the selected points of the active layer. Answers with a job_id.", vec![
            required("path", path(POINT_FILE)),
        ]),
        tool("export_minus_selection", Job, "Exports the active layer without its selected and deleted points. Answers with a job_id.", vec![
            required("path", path(POINT_FILE)),
        ]),
        tool("export_drawing", Job, "Draws what the section box cuts as a 2D drawing at scale 1:1 and writes it as DXF or DWG: the points of the slab behind one face of the box, thinned to one per 5 mm, and for a plan the filled cut with its outlines, from every visible layer with its transform, without deleted points and hidden classes. Needs the section box. The choices given are also put in the Section drawing block of Properties; those left out keep what the block has. Answers with a job_id; the running job reports its stage (reading, tracing, writing), the complete job the points in the slab and drawn, the point spacing used and whether the point limit raised it, the regions and the small ones dropped, the grid cell and main direction of the filled cut, and the file size.", {
            let mut arguments = vec![required("path", path(DRAWING_FILE))];
            arguments.extend(drawing_choices());
            arguments
        }),
        tool("preview_drawing", Job, "Traces the filled cut of the section box as export_drawing would draw it and lays it over the points in the viewport, on the cut plane; when straight_lines is on, blue editable-line contours appear over the measured contours. Nothing is written. The cut is traced whatever fill says. Answers with a job_id; the complete job reports the regions and straight-line statistics. status.result.drawing.preview_shown tells whether it is on screen: it goes away when the section box, the visible layers, a layer transform, the deleted points, the classes shown or the view, slab thickness, squaring, grid or wall thickness change.", drawing_choices()),
        tool("clear_drawing_preview", Command, "Takes the preview of the filled cut off the viewport.", vec![]),
        tool("drawing_view", Command, "Shows the Drawing view in the main area in place of the 3D scene, or the 3D scene again. The view shows the drawing that preview_drawing or export_drawing made last, or the file open_drawing read. Answers with drawing_view as status.result.drawing_view reports it: shown, the source, units, counts, layers with their visibility, extents and the camera. A screenshot while it is shown captures the drawing.", vec![
            required("show", boolean("true to show the drawing, false to return to the 3D scene")),
        ]),
        tool("set_section_drawing_panel", Command, "Shows or hides the Section drawing controls in Properties, as 2D section in the DRAWING group of the ribbon does. Opening requires an enabled section box.", vec![
            required("open", boolean("Whether to show the Section drawing controls")),
        ]),
        tool("open_drawing", Job, "Reads a DXF or DWG file into the Drawing view and shows it: points, lines, polylines with their arcs, circles, arcs, ellipses, solid fills with holes, 2D solids, texts and block references. Other entities are counted by type in skipped, 3D content such as meshes in skipped_3d; neither is shown. A file without units is read as millimetres. Answers with a job_id; the complete job reports the units, layers, points, polylines, fills, texts, inserts and what was skipped.", vec![
            required("path", path("Absolute path of an existing .dxf or .dwg file")),
        ]),
        tool("drawing_zoom_extents", Command, "Zooms the Drawing view so that the whole drawing fits; answers with the camera (center in drawing units, pixels_per_unit). Fails without a drawing.", vec![]),
        tool("set_drawing_layer", Command, "Shows or hides a layer of the drawing in the Drawing view, by its name as status.result.drawing_view.drawing.layers lists it (any case), or every layer with *.", vec![
            required("layer", text("Layer name, or * for all layers", 1, 255)),
            required("visible", boolean("Whether the layer is shown")),
        ]),
        tool("create_drawing", Job, "Makes a plan, an elevation or a section as Create 2D plan / elevation / section in the Project Browser does, from every visible layer with the other settings of the Section drawing block, and shows it in the Drawing view. It is listed under VIEWS, and how it was made (the box, the face, the slab, the settings and the scans) is kept, so that show_drawing makes it again in a later session. Answers with a job_id; the complete job reports its name, guid and kind and the regions of the filled cut.", vec![
            optional("straight_lines", boolean("Add editable straight CAD polylines alongside the original contours")),
            optional("line_tolerance", number_in("Maximum deviation from the original contours in metres; default 0.01", 0.0, 1.0)),
            optional("line_min_length", number_in("Preferred minimum segment length in metres; preserve shorter edges needed for openings and tolerance; default 0.10", 0.0, 10.0)),
            optional("square", boolean("Square the traced cut to its dominant direction within 30 mm; default true")),
            required("kind", choice("What to make", &crate::sheet_dialog::SheetKind::ALL.map(crate::sheet_dialog::SheetKind::key))),
            optional("basis", text("model for the whole 3D model (the default), section_box for the section box while it is on, or the name of a saved view of the active scan with a section box", 1, 64)),
            optional("side", choice("The side an elevation or a section looks at: front looks along +Y, back along -Y, left along +X and right along -X", &["front", "back", "left", "right"])),
            optional("height", number("Height of the cut of a plan made from the model, in scene units; by default 1.20 above the floor of the model")),
            optional("position", number("Where a section made from the model cuts, along the axis it looks along, in scene units; by default the middle of the model")),
            optional("thickness", positive_up_to("Depth of the slab behind the cut of a plan or a section in metres, 0.005 to 5; 0.10 by default", 5.0)),
            optional("sample_percent", number_in("The points used: the share of the points of the scans the drawing is made from, in percent, 0.1 to 100; 10 by default. The same points whatever the crop region, spread over every scan; the filled cut of a plan takes every point", pointcloud_core::MIN_DRAWING_SAMPLE_PERCENT, 100.0)),
            optional("name", text("Name of the drawing; without it the drawing is named after its kind and what it was made from", 1, 96)),
        ]),
        tool("list_drawings", Command, "Lists the drawings of create_drawing made from an open scan, with how each was made and whether it is made and shown in this session, and the previews, exports and opened files of this session.", vec![]),
        tool("show_drawing", Command, "Shows a drawing of create_drawing in the Drawing view by its name, any case. A drawing that is not made in this session yet is made again from how it was made, from its scans, which must be open; the answer then has accepted and a job_id to wait for. The name 3D model shows the 3D model, as a click on its row does: the active view lets go and its annotations are hidden.", vec![
            required("name", text("Name of the drawing as list_drawings gives it", 1, 96)),
        ]),
        tool("delete_drawing", Command, "Deletes a drawing of create_drawing by its name, any case, with how it was made.", vec![
            required("name", text("Name of the drawing as list_drawings gives it", 1, 96)),
        ]),
        tool("set_browser_group", Command, "Opens or collapses a group of the Project Browser: scans, classes, views, sheets or bcf, a kind under views (3d, plans, elevations, sections, files), or the scans of one folder as folder: followed by the path of the folder. Collapsing changes nothing that is loaded or shown; the window keeps the choice. status.result.project_browser reports the groups, what VIEWS lists and, as shown, the row that is highlighted.", vec![
            required("group", text("The group", 1, 4096)),
            required("open", boolean("true to open the group, false to collapse it")),
        ]),
        tool("tear_off_tab", Command, "Moves the active document into a native window with its own document strip and camera. Closing that window docks its documents back into the main window. Closing the main window exits all native windows.", vec![]),
        tool("dock_pane_window", Command, "Docks a torn-off native pane window back into the main window, preserving its documents and cameras. window is the logical window id reported by list_panes; 0 is the main window and cannot be docked.", vec![required("window", ordinal("Logical window identifier from list_panes"))]),
        tool("list_panes", Command, "Reports the current document pane layout, active document, per-pane link flags and the linked_photo_count of scene documents. A document belongs to exactly one pane; the model remains open. Does not open scans or change the layout.", vec![]),
        tool("split_pane", Command, "Moves the active document into a new pane beside its current pane. Requires another document in the original pane and at most eight panes. Each pane keeps its own camera; selection, measurements and section geometry remain shared. side is left, right, above or below.", vec![required("side", choice("Where to put the new pane", &["left", "right", "above", "below"]))]),
        tool("set_pane_linked", Command, "Enables or disables linking for a document pane reported by list_panes. Linked 3D panes show camera positions and directions of visible linked photo panes without changing their own camera. Selecting a photo mark in a linked 3D pane updates an existing photo tab in a different linked pane while keeping the 3D pane active. The link flag survives a layout restart.", vec![required("pane", ordinal("Logical pane identifier from list_panes")), required("linked", boolean("true to link this pane; false to unlink it"))]),
        tool("list_tabs", Command, "Lists the tabs above the main area in their order: the 3D model first, which never closes, then saved views, drawings, sheets and the current E57 photo tab in the order they were opened. Each has index, name (3D model for the 3D model in every language), kind (model, view, drawing, file, sheet or photo), guid or path, active, closable and locked (a locked view or drawing); active is the index of the active tab. A view of a scan that is not the active one, or a drawing of scans that are not open, stays open but is listed again only with its scan. status.result.view_tabs reports the same.", vec![]),
        at_least_one(tool("show_tab", Command, "Shows an open tab as a click on it does, by its index or its name (any case) as list_tabs gives them. The 3D model gets back its own camera, section box and colour mode; a saved view that the scene still has is shown as it was left, else as it was saved; a drawing comes back zoomed as it was left. A drawing that is not made in this session yet is made from how it was made, and the answer then has accepted and a job_id. Refused while Settings, the dialog of Create 2D or the card of the Pointcloud to Drawing wizard is open. Answers with the tabs as list_tabs gives them and shown, the name of the tab.", vec![
            optional("name", text("Name of the tab as list_tabs gives it, any case", 1, 255)),
            optional("index", ordinal("Place of the tab as list_tabs gives it; 0 is the 3D model")),
        ])),
        at_least_one(tool("close_tab", Command, "Closes an open tab as its × does, by its index or its name (any case) as list_tabs gives them; the view or drawing itself stays under VIEWS. When it was the active tab, the tab after it is shown, else the one before it. The tab of the 3D model does not close. Answers with the tabs as list_tabs gives them and closed, the name of the tab.", vec![
            optional("name", text("Name of the tab as list_tabs gives it, any case", 1, 255)),
            optional("index", ordinal("Place of the tab as list_tabs gives it; the 3D model at 0 does not close")),
        ])),
        tool("set_sheet_crop", Command, "Sets the crop region of a drawing of create_drawing, as dragging its handles in the Drawing view or the Crop region section of Properties does, and makes the drawing again under the same name; only the faces of its box in the plane of the drawing move. The drawing is made from the points it read before, without reading the scans, as long as the cut, the depth and the points used stay; a region that grows reads only what it adds. Give rect alone, or any of the figures. Answers with accepted, a job_id and the new crop, or with changed: false.", vec![
            optional("name", text("Name of the drawing as list_drawings gives it; without it the drawing shown in the Drawing view", 1, 96)),
            optional("rect", list("The crop region as [[left, bottom], [right, top]] in the units and coordinates of the drawing, as list_drawings gives it under crop.rect", numbers("A corner [u, v]", 2), 2, 2)),
            optional("width", positive("Width of the crop region in metres, at least 0.10, about its centre")),
            optional("height", positive("Height of the crop region in metres, at least 0.10, about its centre")),
            optional("center", numbers("The centre: the model X and Y for a plan; for an elevation or a section its place along the box and its height", 2)),
            optional("rotation", number("The turn of the box of a plan in degrees, counter-clockwise seen from above")),
            optional("cut", number("A plan: the height of the cut. An elevation or a section: where the cut lies along the direction it looks, measured along the box")),
            optional("depth", positive("The view depth behind the cut in metres: the slab of a plan or a section (0.005 to 5), the depth of the box of an elevation")),
            optional("sample_percent", number_in("The points used, in percent, 0.1 to 100; the points drawn are thinned from that share, while the filled cut of a plan takes every point. Another share of an elevation or a section reads the slab again", pointcloud_core::MIN_DRAWING_SAMPLE_PERCENT, 100.0)),
        ]),
        tool("select_crop_region", Command, "Selects the crop region of the drawing the Drawing view shows, as a click on its outline does: it is drawn thicker with its handles, and the Crop region section of Properties, with its figures and the points used, comes first in Properties. false deselects it, as Escape or a click elsewhere on the sheet does. Answers with selected, changed and the crop; refused while the Drawing view shows no crop region.", vec![
            required("selected", boolean("true to select the crop region, false to deselect it")),
        ]),
        tool("drag_crop_handle", Command, "Drags a handle of the crop region of the drawing the Drawing view shows to a point of the drawing, as the pointer does: the side or the two sides it moves go there, with the size in whole centimetres and at least 0.10 m. With release false the handle is held and the region is drawn as during a drag, with its size; let go (the default), the drawing is made again in place, with a job_id.", vec![
            required("handle", choice("The handle", &["left", "right", "bottom", "top", "bottom_left", "bottom_right", "top_left", "top_right"])),
            required("to", numbers("The point [u, v] of the drawing, in its units and coordinates, as list_drawings gives crop.rect", 2)),
            optional("release", boolean("false to hold the handle there without letting go; true by default")),
        ]),
        tool("duplicate_view", Command, "Duplicates a row of VIEWS in the Project Browser: a saved view of the active scan, a drawing of create_drawing (with the drawing as it is made, without computing it again) or the 3D model (the current 3D view, with the section box while it is on, saved as a view). The copy is named with \" (2)\" or the next free number after the name, listed right below the original, shown, and changes on its own. Answers with its kind, name and guid; a drawing that is not made yet is made, with a job_id, and when it cannot be made now no copy is kept.", vec![
            required("name", text("Name of the view or drawing, any case; 3D model for the default 3D view", 1, 96)),
            optional("kind", choice("What the name is; without it a saved view of that name, else a drawing, else the 3D model", &["model", "view", "drawing"])),
        ]),
        tool("rotate_crop", Command, "Turns what the keys R and then O turn: the crop region of a plan of create_drawing, counter-clockwise on the sheet (its box turns as far about the vertical through the centre of the region and the plan is made again upright in it, with a job_id), or in the 3D view the section box about its centre. With apply false the turn starts as RO starts it, shown at the angle given, and waits for Enter, a click, Escape or this command with apply true and no degrees. status.result.turning reports a turn under way.", vec![
            optional("name", text("Name of a plan as list_drawings gives it; without it the plan shown in the Drawing view, or the section box in the 3D view", 1, 96)),
            optional("degrees", number_in("The turn in degrees, counter-clockwise", -3600.0, 3600.0)),
            optional("apply", boolean("false to start the turn and show it without applying it; true by default")),
        ]),
        tool("list_sheets", Command, "Lists the sheets of SHEETS in the Project Browser: paper of the A series with a border and a title block, on which saved 3D views and drawings of create_drawing are placed. Each has guid, number, name, paper (a4 to a0), orientation, size_mm, the title block (project, date, drawn_by, scale: the scale of its drawings when they share one, such as 1:100, else as indicated, in every language; null without a drawing) and shown, and its viewports with index, id, kind (view or drawing), guid and name of what they show, title, centre and size in millimetres on the paper from its lower left corner, the scale of a drawing, and shows: drawing, image (with pixels and dpi), waiting (with why, such as a drawing still being made) or missing when the view or drawing was deleted. Every sheet is listed as it shows now, also one not shown: the names of its views as they are and its images in the proportions of their pictures.", vec![]),
        tool("create_sheet", Command, "Makes a new sheet, as New sheet… under SHEETS does, keeps it beside the saved views and shows it in a tab. Without choices it is the next number and Sheet N (in every language) on A3 lying. Answers with the sheet as list_sheets gives it.", sheet_fields(false)),
        at_least_one(tool("update_sheet", Command, "Changes the number, name, paper, orientation or a field of the title block of a sheet, as Properties does while the sheet is shown and nothing on it is selected; what is left out stays. A drawing keeps its scale and a 3D view its size on other paper. Answers with the sheet.", sheet_fields(true))),
        tool("duplicate_sheet", Command, "Duplicates a sheet with the views placed on it, named with \" (2)\" or the next free number, right below it, and shows the copy. Answers with the copy.", vec![
            optional("sheet", sheet_name()),
        ]),
        tool("delete_sheet", Command, "Deletes a sheet; the views and drawings on it stay. Its tab closes.", vec![
            optional("sheet", sheet_name()),
        ]),
        tool("show_sheet", Command, "Shows a sheet in its tab, as a click on its row does: the paper on grey, looked at as it was left. A drawing placed on it that is not made in this session is made in the background, one after another; list_sheets tells when every viewport shows its drawing. Refused while Settings is open. Answers with the sheet.", vec![
            optional("sheet", sheet_name()),
        ]),
        tool("place_view", Command, "Places a saved 3D view of the active scan or a drawing of create_drawing on a sheet, as dragging its row of VIEWS onto the paper or Place view in Properties does. A drawing shows its crop region with every layer at its scale (1:100 unless given); a 3D view shows its snapshot, the picture the viewport took when it last showed the view without its view cube, section box handles and other controls, at about 200 dpi made smaller to fit, and keeps the proportions of its picture. Without at it goes to the first free place inside the border, clear of the title block and the other views. The viewport follows its view: a drawing made again, a crop region changed, a view renamed or updated show on the sheet. Answers with the sheet and viewport, the id of the new viewport.", vec![
            optional("sheet", sheet_name()),
            required("name", text("Name of the saved view or the drawing, any case", 1, 96)),
            optional("kind", choice("What the name is; without it a saved view of that name, else a drawing", &["view", "drawing"])),
            optional("at", numbers("The middle of the viewport [x, y] in millimetres from the lower left corner of the paper", 2)),
            optional("scale", sheet_scale()),
        ]),
        at_least_one(tool("update_viewport", Command, "Changes a viewport on a sheet, as dragging it on the paper and its section of Properties do: its place, the scale of a drawing (its size follows its crop region), the size of the image of a 3D view (give a width or a height with the other null to keep its proportions; with both it takes the largest size of its proportions within them) and its title. Answers with the sheet.", vec![
            optional("sheet", sheet_name()),
            required("viewport", viewport_name()),
            optional("at", numbers("The middle of the viewport [x, y] in millimetres from the lower left corner of the paper", 2)),
            optional("size", list("Width and height of the image of a 3D view in millimetres, 5 to 2000; one may be null", json!({"type": ["number", "null"]}), 2, 2)),
            optional("scale", sheet_scale()),
            optional("title", text("The title under the viewport; empty for the name of its view", 0, 96)),
        ])),
        tool("remove_viewport", Command, "Takes a viewport off a sheet, as Delete does while it is selected; its view or drawing stays. Answers with the sheet and removed, the title it had.", vec![
            optional("sheet", sheet_name()),
            required("viewport", viewport_name()),
        ]),
        tool("export_sheet_pdf", Job, "Writes a sheet as a PDF of one page the size of its paper: the drawings and the title block as vectors, the 3D views as images, the texts in Helvetica. The drawings on it must be made in this session: show_sheet makes them. Answers with a job_id; the complete job reports the path and the bytes written.", vec![
            optional("sheet", sheet_name()),
            required("path", path("Absolute destination ending in .pdf")),
        ]),
        at_least_one(tool("lock_view", Command, "Locks a saved 3D view of the active scan, a drawing of create_drawing or a viewport on a sheet, as Locked in Properties, the padlock of the row of a drawing or a viewport, or the padlock on the tab of a locked view or drawing does. While a locked 3D view holds the scene, shown or behind a drawing, a sheet or the File view, orbiting, panning, zooming, walking, the view cube and the section box leave it as it is, and update_camera_view and the commands that move the camera or the box are refused with \"<name> is locked\"; it can still be renamed, duplicated (the copy is unlocked), deleted and annotated. A locked drawing keeps its crop region, its turn and the points it uses (set_sheet_crop, drag_crop_handle and rotate_crop are refused) and still pans, zooms and takes annotations. A locked viewport is not moved, resized, scaled or removed. The lock is kept. Answers with kind, name and locked.", lock_arguments())),
        at_least_one(tool("unlock_view", Command, "Unlocks what lock_view locked, named the same way. Answers with kind, name and locked.", lock_arguments())),
        tool("annotate_drawing", Command, "Places a text, a dimension, a leader or a line on a plan, an elevation or a section of create_drawing, as the Text, Dimension, Leader and Line tools of the VIEWS group do in the Drawing view. Points are in the units and coordinates of the drawing, as the Drawing view shows them under the pointer; the points of a dimension, the arrow point of a leader and the ends of a line snap to an end or a corner of a line drawn within 0.25 m unless snap is false. The annotation is kept with the drawing at points of the model on its plane, so it stays when the drawing is made again, also while the drawing is locked. Sizes are those of the paper at the annotation scale of the drawing (1:100 by default): text 2.5 mm high unless height is given. A dimension shows the distance in the model in millimetres, rounded to 10 mm at 1:100 and 5 mm at 1:50, unless text is given; its line lies offset to the left of the direction from from to to (1 m below a horizontal one by default). Answers with id, kind, reading (the text or value it shows), its points and the annotations of the drawing.", vec![
            optional("name", text("The drawing by its name as list_drawings gives it; without it the drawing shown", 1, 96)),
            required("kind", choice("What to place", &["text", "dimension", "leader", "line"])),
            optional("at", numbers("The start of the baseline of a text [x, y] in drawing units", 2)),
            optional("from", numbers("The first point of a dimension or a line, or the point a leader points at, [x, y] in drawing units", 2)),
            optional("to", numbers("The second point of a dimension or a line, or where the text of a leader goes, [x, y] in drawing units", 2)),
            optional("offset", number("How far the line of a dimension lies from its points, in drawing units, to the left of the direction from from to to")),
            optional("text", text("The text of a text or a leader; for a dimension a value in place of the measured one", 1, 240)),
            optional("height", number_in("The height of the text on the paper in millimetres, 0.5 to 50; 2.5 by default", 0.5, 50.0)),
            optional("snap", boolean("false to keep the points as given; true by default")),
        ]),
        tool("annotate_sheet", Command, "Places a text or a line on the paper of a sheet, as the Text and Line tools of the VIEWS group do on a sheet. Points are in millimetres from the lower left corner of the paper. Answers with id and the notes of the sheet.", vec![
            optional("sheet", sheet_name()),
            required("kind", choice("What to place", &["text", "line"])),
            optional("at", numbers("The start of the baseline of a text [x, y] in millimetres", 2)),
            optional("from", numbers("The start of a line [x, y] in millimetres", 2)),
            optional("to", numbers("The end of a line [x, y] in millimetres", 2)),
            optional("text", text("The text", 1, 240)),
            optional("height", number_in("The height of the text in millimetres, 0.5 to 50; 2.5 by default", 0.5, 50.0)),
        ]),
        tool("export_drawing_file", Job, "Writes a plan, an elevation or a section of create_drawing as it is made, with every layer and its annotations, as DXF or DWG, as Export DXF/DWG… in the Drawing view does: texts on OPS-TEXT, real DIMENSION entities with their definition points on OPS-DIMENSIONS with a dimension style of the annotation scale (such as OPS-1-100, the value in millimetres), leaders with their text on OPS-LEADERS and lines on OPS-LINES. The drawing must be made in this session (show_drawing makes it). Answers with a job_id; the complete job reports the path and the bytes written.", vec![
            optional("name", text("The drawing by its name as list_drawings gives it; without it the drawing shown", 1, 96)),
            required("path", path(DRAWING_FILE)),
        ]),
        tool("open_in_cad_viewer", Command, "Opens a DXF or DWG file in the CAD viewer: the Open CAD Studio that comes with the application, else the program chosen in Settings, else an installed Open CAD Studio, started read-only and without waiting for it; without any of them the file goes to the program the system has for it. Without a path it opens the last file that a drawing, faces or mesh export wrote. Answers with the path, the viewer program (null for the system program) and read_only. status.result.cad_viewer tells which viewer was found.", vec![
            optional("path", path("Absolute path of an existing .dxf or .dwg file; without it the last exported one")),
        ]),
        tool("cancel_drawing", Command, "Cancels the running section drawing or preview; the step under way ends first, and an existing file at the destination is left as it is.", vec![]),
        tool("export_recap", Job, "Prepares the active scan for Autodesk ReCap: an E57 with its camera images and a companion file with the official import steps. ReCap creates RCP/RCS when this E57 is imported and saved.",vec![required("path",path("Absolute .e57 destination"))]),
        tool("merge_visible", Job, "Merges the visible layers, with their deletions and transforms, into one file. Answers with a job_id.", vec![
            required("path", path(LAS_FILE)),
            optional("keep_stations_photos", boolean("Keep stations and photos for E57 output (default true); false writes only world-space points")),
        ]),
        tool("cancel_merge", Command, "Cancels the running merge.", vec![]),
        tool("bag3d", Job, "Downloads the buildings of the Dutch 3D BAG register inside a box in RD New coordinates of at most 2 by 2 km and about 5,000 buildings, writes them as a georeferenced OBJ mesh and opens that as a layer. Needs an internet connection. Answers with a job_id; the running job reports the page it is at, the complete job the buildings, vertices, triangles and pages. A denser area fails after the first page with the number of buildings it holds.", vec![
            required("bbox", numbers(RD_BOX, 4)),
            required("lod", choice("Level of detail of the building models", &["1.2", "1.3", "2.2"])),
            required("path", path(OBJ_FILE)),
        ]),
        tool("cancel_bag3d", Command, "Cancels the running 3D BAG download; the request under way ends first, and an existing file at the destination is left as it is.", vec![]),
        tool("list_extensions", Command, "Lists the extensions: the optional features built into the application and the installed extensions, programs that drive the window through this API. Each has id, name, version, description, author, category, builtin, uses_network and enabled; an installed one also its folder, the command it starts, what it declares it uses (network, files_outside_folder, commands), its action buttons on File → Extensions and File view tiles, and run (the run under way, or null). problems lists installed extensions that could not be read, with the reason.", vec![]),
        tool("set_extension_enabled", Command, "Switches an extension, built in or installed, on or off and keeps that for later sessions. When the answer has saved false the choice could not be written and holds for this session only; save_error says why. Switching bag3d off closes its panel, stops a running download and makes the bag3d tool fail; switching an installed extension off takes its buttons and tiles away and stops a run of it.", vec![
            required("id", text("Id of the extension, as list_extensions gives it, such as bag3d", 3, 64)),
            required("enabled", boolean("Whether the extension is switched on")),
        ]),
        tool("install_extension", Command, "Copies an extension from a folder, the extension.json in a folder or a .zip archive into a staging folder, checks it (manifest, size, paths, no links, icons) and shows the user in the window what it declares, asking to confirm the install, since it runs a program. Answers once the dialog is shown, with what the extension declares and the version it replaces, or with the reason it was refused. Only the user can confirm; status.result.extensions.dialog tells whether the dialog is still open, and list_extensions lists the extension once it is installed.", vec![
            required("path", path("Absolute path of the folder of the extension, its extension.json or a .zip archive")),
        ]),
        tool("run_extension", Command, "Starts an installed and enabled extension as a click on its button does: its program runs in its folder with OPS_API_PORT, OPS_API_TOKEN, OPS_EXTENSION_ID and OPS_CONTEXT, and its output goes to a log file. Answers with the number of the run and the paths of its log and context file; status.result.extensions.running lists the runs under way. Refused while it runs already.", vec![
            required("id", text("Id of the installed extension, as list_extensions gives it", 3, 64)),
            optional("entry", text("Id of one of its ribbon buttons or File view tiles, whose arguments are added to the command; without it none are", 1, 64)),
        ]),
        tool("stop_extension", Command, "Stops the run of an extension, and what it started: on Windows at once, elsewhere after 1.5 seconds at the latest. The status bar then says it stopped.", vec![
            required("id", text("Id of the extension that runs", 3, 64)),
        ]),
        tool("show_message", Command, "Shows a message in the status bar of the window. A message from a run of an extension starts with the name of the extension.", vec![
            required("text", text("The message, on one line; line breaks become spaces", 1, 300)),
        ]),
        tool("report_progress", Command, "Shows how far a task is: for a run of an extension beside its name in the status bar, with a bar; otherwise in the status line, until 100 is reported.", vec![
            required("percent", number_in("How far the task is, from 0 to 100", 0.0, 100.0)),
            optional("text", text("What the task is doing", 0, 120)),
        ]),
        tool("choose_path", Job, "Asks the user for a path with a dialog of the window: an existing file (open), a file to write (save) or a folder. Answers with a job_id at once; the job is complete with the path the user chose, or cancelled. The dialog of a run of an extension names the extension in its title. One dialog at a time.", vec![
            required("mode", choice("What is asked for", &["open", "save", "folder"])),
            optional("title", text("Title of the dialog", 1, 120)),
            optional("filters", list("Kinds of file the dialog offers", object(vec![
                required("name", text("Name of the kind, such as CSV table", 1, 60)),
                required("extensions", list("Extensions without the dot, such as csv", text("Extension of letters and digits", 1, 16), 1, 16)),
            ]), 0, 8)),
            optional("file_name", text("File name a save dialog proposes", 1, 120)),
            optional("directory", path("Absolute path of the folder the dialog starts in")),
        ]),
        tool("context", Command, "Reports what the window shows, as the context file of a run of an extension does: the version and language of the application, the active scan (index, path, points, remaining, selected, bounds), the number of scans, the selected points, the section box (min, max, rotation, or null), the tab shown (kind and name), whether the Drawing view and the File view are shown, and for a run its extension.", vec![]),
        tool("file_view", Command, "Opens the File view over the model, on a page when one is named, or closes it and returns to the model. A screenshot needs it closed. Opening is refused while the Settings dialog, the card of the Pointcloud to Drawing wizard or the card of Mesh Pointcloud is open.", vec![
            required("open", boolean("true to show the File view, false to return to the model")),
            optional("page", choice("Page to show, only with open true; without it the view opens on workspace, or keeps the page it shows", &crate::file_view::FilePage::ids())),
        ]),
        tool("mesh_wizard", Command, "Shows the card of Mesh Pointcloud, the wizard behind Mesh and the four method buttons of the SURFACE group, or takes it away; a job of the wizard goes on when it is taken away. Its three steps: method, with four choices (closed: a closed solid of a room or a building; terrain: a 2.5D ground surface; surface: an open surface that follows the points; faces: the planar faces of walls, floors and roofs and round columns and pipes) and what they work on (the active scan, the visible scans, the section box and the selection, with about how many points); options, the settings of that method with their defaults and a recommended preset (set_closed_mesh_settings, set_surface_settings and set_face_settings set the same values); and run, the progress of its job with cancel, or its result in figures with Show in model, Export and Back to options. The jobs themselves start with mesh and detect_faces, or with the Run button of the card. With open true the card opens on the run step of a job that runs, unless step or method say otherwise; it closes the File view, turns the card of Pointcloud to Drawing into its strip, and is refused while the Settings dialog is open. The card covers the model: a screenshot of the scene is refused while it is shown, and one with window true captures the card. Answers with mesh_wizard as status.result.mesh_wizard reports it: open, step, method, running (the method whose job runs, or null), run_ready and run_reason (why the method shown cannot start, in the language in use), recommended (whether its options are the recommended ones), run_state (idle, choosing, running, done, cancelled or failed), result_scan (the scan that holds the result of the method shown, which Show in model and Export of the run step act on, or null) and scope.", vec![
            required("open", boolean("true to show the card, false to take it away")),
            optional("step", choice("Step to show, only with open true; without it the card shows the step it showed last, or the run step of a job that runs", &crate::mesh_wizard::WizardStep::ids())),
            optional("method", choice("Method to show, only with open true; it keeps its own options", &crate::mesh_wizard::MeshMethod::ids())),
        ]),
        tool("mesh_to_plans_view", Command, "Shows the Pointcloud to Drawing wizard, the card that makes plans, sections, elevations, a site plan and a model of a building step by step, or takes it away. With open true it is shown as its card over the window, on a step when one is named, and with minimized true as a strip above the scene instead: the card covers the model, so a screenshot is refused while it is shown, and the strip covers nothing. Opening closes the File view and is refused while the Settings dialog is open. Answers with mesh_to_plans as status.result.mesh_to_plans reports it: open, minimized, the step shown, whether Next may leave it (next_ready, with next_reason when not) and the id, number, name and status of every step.", vec![
            required("open", boolean("true to show the wizard, false to take it away; what its steps hold stays")),
            optional("step", choice("Step to show, only with open true; without it the wizard keeps the step it shows", &crate::mesh_to_plans::WizardStep::ids())),
            optional("minimized", boolean("Only with open true: true shows the wizard as the strip above the scene, false or absent as the card")),
        ]),
        tool("mesh_to_plans_action", Command, "Does what a button of the Pointcloud to Drawing wizard does on the step it shows, whether the wizard is shown or not: run starts a job for that step and run_all one for every step not yet confirmed or skipped (answering with its job_id for job and wait_for_job), confirm accepts a step that waits for confirmation (for step 0, prepare, this is Confirm levels), skip skips an optional step, cancel stops the running job, back and next go to the step before or after it, and resume opens the project in folder (or the project file folder names) on the first step that is not done, as Resume in the Project Browser does. Step 0 reads the shown scans: it finds the box around the building, the main direction of its walls, the footprint and the levels with their heights to the millimetre, and writes the project file and survey/profile.csv and survey/top.png in the project folder. Refused when the button would be disabled, with the reason. Answers with mesh_to_plans as status.result.mesh_to_plans reports it, including the project file and, after step 0, prepare with the frame and the levels above P.", vec![
            required("action", choice("What to do", &["run", "run_all", "confirm", "skip", "cancel", "back", "next", "resume"])),
            optional("folder", path("Absolute path of the folder of a new project, before it was first written (by default Documents/OPS Pointcloud to Drawing/<name of the first scan>); for resume the folder or file of the project to open")),
        ]),
        tool("mesh_to_plans_level", Command, "Does what the page of step 0 (prepare) of the Pointcloud to Drawing wizard does with a level, once step 0 has run. The level named by its id (as status.result.mesh_to_plans.prepare.levels lists them: 00 for the floor that is P, 01 and up above it, -01 and down below it, R for the roof) is selected; then it gets name, cut_height and floor_above_p when they are given, and then action is done: select (nothing more), show (Show in model: the card becomes the strip and the section box takes that storey; mesh_to_plans_view with open true puts the box back), set_peil (that whole floor becomes P and the others are numbered from it), merge (with the level above it), remove, or add (a level 3 m above the selected or highest floor; level may be left out). Confirmed levels can only be selected and shown. Answers with mesh_to_plans as status.result.mesh_to_plans reports it.", vec![
            optional("level", text("Id of the level, as prepare.levels lists it; required except for add", 1, 64)),
            optional("action", choice("What to do after the changes; select by default", &crate::mesh_to_plans::LEVEL_ACTIONS)),
            optional("name", text("New name of the level", 1, 60)),
            optional("cut_height", number_in("Height of the cut of its plan above its floor, in metres", 0.3, 3.0)),
            optional("floor_above_p", number_in("New height of its floor above P, in metres; ceiling and slab move along", -1000.0, 1000.0)),
        ]),
        tool("list_instances", ListInstances, "Lists the running Open Pointcloud Studio windows (process ID, port, version, start time) and which one the tools drive.", vec![]),
        at_least_one(tool("select_instance", SelectInstance, "Chooses the running window that the other tools drive, by process ID or port (at least one of them) as list_instances gives them.", vec![
            optional("pid", integer_in("Process ID", 1, u64::from(u32::MAX))),
            optional("port", integer_in("Command API port", 1, 65_535)),
        ])),
        tool("start_instance", StartInstance, "Starts a new window, optionally opening files, waits until its command API answers and chooses it.", vec![
            optional("files", list("Absolute paths of files, folders or scan project files to open", path("Absolute path"), 0, 64)),
        ]),
    ]
}

pub fn tools() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(table)
}

pub fn find(name: &str) -> Option<&'static Tool> {
    tools().iter().find(|tool| tool.name == name)
}

/// The commands of the local API: every one has the tool of its name.
pub fn command_names() -> Vec<&'static str> {
    tools()
        .iter()
        .filter(|tool| matches!(tool.kind, Kind::Command | Kind::Job | Kind::Screenshot))
        .map(|tool| tool.name)
        .collect()
}

/// What a tool call returns: its content blocks, the JSON it reports, and
/// whether it failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub content: Vec<Value>,
    pub structured: Value,
    pub is_error: bool,
}

impl Outcome {
    fn json(value: Value, is_error: bool) -> Self {
        Self {
            content: vec![json!({"type": "text", "text": value.to_string()})],
            structured: value,
            is_error,
        }
    }

    /// An answer of the command API, which fails when `ok` is false.
    fn answer(value: Value) -> Self {
        let failed = value.get("ok") == Some(&Value::Bool(false));
        Self::json(value, failed)
    }

    pub fn error(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            content: vec![json!({"type": "text", "text": message})],
            structured: json!({"ok": false, "error": message}),
            is_error: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    UnknownTool,
    InvalidArguments(String),
}

/// Carry out a tool call. Arguments that do not fit the tool's schema are
/// refused before anything is sent; `cancelled` ends waits early.
pub fn call(
    name: &str,
    arguments: Option<&Value>,
    link: &mut dyn Link,
    cancelled: &dyn Fn() -> bool,
) -> Result<Outcome, CallError> {
    let tool = find(name).ok_or(CallError::UnknownTool)?;
    let empty = Value::Object(Map::new());
    let arguments = arguments.unwrap_or(&empty);
    validate_arguments(&tool.schema, arguments).map_err(CallError::InvalidArguments)?;
    let mut arguments = arguments.clone();
    whole_numbers_as_integers(&tool.schema, &mut arguments);
    let mut arguments = arguments.as_object().cloned().unwrap_or_default();
    let outcome = match tool.kind {
        Kind::Command => send(link, tool.name, arguments),
        Kind::Job => {
            let wait = arguments
                .remove("wait_seconds")
                .and_then(|value| value.as_f64())
                .unwrap_or(0.0);
            run_job(link, tool.name, arguments, wait, cancelled)
        }
        Kind::Screenshot => screenshot(link, arguments),
        Kind::WaitForJob => {
            let id = arguments["id"].as_str().unwrap_or_default().to_owned();
            let timeout = timeout(&arguments);
            match wait_for_job(link, &id, timeout, cancelled) {
                Ok((job, timed_out)) => {
                    job_outcome(json!({"ok": true, "job": job, "timed_out": timed_out}))
                }
                Err(error) => Outcome::error(error),
            }
        }
        Kind::WaitUntilIdle => wait_until_idle(link, timeout(&arguments), cancelled),
        Kind::ListInstances => Outcome::json(link.list_instances(), false),
        Kind::SelectInstance => {
            let pid = arguments.get("pid").and_then(Value::as_u64);
            let port = arguments.get("port").and_then(Value::as_u64);
            let pid = pid.and_then(|pid| u32::try_from(pid).ok());
            let port = port.and_then(|port| u16::try_from(port).ok());
            match link.select_instance(pid, port) {
                Ok(value) => Outcome::json(value, false),
                Err(error) => Outcome::error(error),
            }
        }
        Kind::StartInstance => {
            let files: Vec<PathBuf> = arguments
                .get("files")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect();
            if let Some(relative) = files.iter().find(|file| !file.is_absolute()) {
                return Err(CallError::InvalidArguments(format!(
                    "{} is not an absolute path",
                    relative.display()
                )));
            }
            match link.start_instance(&files) {
                Ok(value) => Outcome::json(value, false),
                Err(error) => Outcome::error(error),
            }
        }
    };
    Ok(outcome)
}

/// The command API body of a command: its name and its arguments.
pub fn command_body(name: &str, arguments: Map<String, Value>) -> Value {
    let mut body = arguments;
    body.insert("command".into(), Value::from(name));
    Value::Object(body)
}

fn send(link: &mut dyn Link, name: &str, arguments: Map<String, Value>) -> Outcome {
    match link.exec(&command_body(name, arguments)) {
        Ok(answer) => Outcome::answer(answer),
        Err(error) => Outcome::error(error),
    }
}

fn timeout(arguments: &Map<String, Value>) -> Duration {
    let seconds = arguments
        .get("timeout_seconds")
        .and_then(Value::as_f64)
        .unwrap_or(60.0);
    Duration::from_secs_f64(seconds.clamp(0.0, WAIT_LIMIT))
}

/// A job's final answer fails when the job failed.
fn job_outcome(value: Value) -> Outcome {
    let failed = value["job"]["state"] == "failed";
    Outcome::json(value, failed)
}

fn run_job(
    link: &mut dyn Link,
    name: &str,
    arguments: Map<String, Value>,
    wait: f64,
    cancelled: &dyn Fn() -> bool,
) -> Outcome {
    let answer = match link.exec(&command_body(name, arguments)) {
        Ok(answer) => answer,
        Err(error) => return Outcome::error(error),
    };
    let id = answer["job_id"].as_str().map(str::to_owned);
    let (Some(id), true) = (id, wait > 0.0) else {
        return Outcome::answer(answer);
    };
    match wait_for_job(link, &id, Duration::from_secs_f64(wait), cancelled) {
        Ok((job, timed_out)) => {
            let mut value = answer;
            value["job"] = job;
            value["timed_out"] = Value::Bool(timed_out);
            job_outcome(value)
        }
        Err(error) => Outcome::error(error),
    }
}

/// Poll a job until it no longer runs, the time is up or the call is
/// cancelled. Returns the job and whether it still runs.
fn wait_for_job(
    link: &mut dyn Link,
    id: &str,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Value, bool), String> {
    let deadline = Instant::now() + timeout;
    loop {
        let answer = link.exec(&json!({"command": "job", "id": id}))?;
        if answer["ok"] != true {
            return Err(answer["error"]
                .as_str()
                .unwrap_or("the job could not be read")
                .to_owned());
        }
        let job = answer["job"].clone();
        if job["state"] != "running" {
            return Ok((job, false));
        }
        if Instant::now() >= deadline || cancelled() {
            return Ok((job, true));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// What `status.result` shows to be under way.
pub fn busy(result: &Value) -> Vec<&'static str> {
    let mut busy = Vec::new();
    if result["imports"]
        .as_array()
        .is_some_and(|imports| !imports.is_empty())
    {
        busy.push("imports");
    }
    if result["clouds"].as_array().is_some_and(|clouds| {
        clouds
            .iter()
            .any(|cloud| cloud["las_preview_pending"] == true)
    }) {
        busy.push("las_preview");
    }
    for (key, name) in [
        ("index_progress", "index"),
        ("scale", "scale"),
        ("mesh", "mesh"),
        ("merge", "merge"),
        ("bag3d", "bag3d"),
    ] {
        if result[key].is_object() {
            busy.push(name);
        }
    }
    for (key, name) in [
        ("selection_pending", "selection"),
        ("selection_bounds_pending", "selection_bounds"),
        ("section_align_pending", "section_align"),
        ("thin_pending", "thin"),
        ("registration_pending", "registration"),
        ("mesh_export_pending", "mesh_export"),
        ("detail_pending", "points"),
        ("project_pending", "project"),
    ] {
        if result[key] == true {
            busy.push(name);
        }
    }
    if result["photos_loading"]
        .as_u64()
        .is_some_and(|count| count > 0)
    {
        busy.push("photos");
    }
    if ["listing", "decoding"].into_iter().any(|key| {
        result["photos"][key]
            .as_u64()
            .is_some_and(|count| count > 0)
    }) {
        busy.push("file_photos");
    }
    if result["views"]["snapshots_pending"]
        .as_u64()
        .is_some_and(|count| count > 0)
    {
        busy.push("snapshots");
    }
    if result["views"]["export_pending"] == true {
        busy.push("bcf_export");
    }
    if result["drawing"]["job"].is_object() {
        busy.push("drawing");
    }
    if !result["drawing_view"]["reading"].is_null() {
        busy.push("drawing_view");
    }
    if result["closed_mesh"]["job"].is_object() {
        busy.push("closed_mesh");
    }
    if result["faces"]["job"].is_object() {
        busy.push("faces");
    }
    if result["faces"]["export_pending"] == true {
        busy.push("faces_export");
    }
    if result["section_fill"]["pending"] == true {
        busy.push("section_caps");
    }
    if result["mesh_to_plans"]["job"].is_object() {
        busy.push("mesh_to_plans");
    }
    if result["colour_from_photos"]["job"].is_object() {
        busy.push("colour_from_photos");
    }
    if result["texture_export"].is_object() {
        busy.push("texture");
    }
    if result["sheets"]["export_pending"] == true {
        busy.push("sheet_pdf");
    }
    if result["drawing_annotations"]["export_pending"] == true {
        busy.push("drawing_file");
    }
    busy
}

/// Poll the status until nothing is under way in `QUIET_LOOKS` looks in a
/// row. They span half a second, longer than the 220 ms after a camera
/// change before the window starts reading the points for it.
fn wait_until_idle(
    link: &mut dyn Link,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Outcome {
    const QUIET_LOOKS: u32 = 3;
    let started = Instant::now();
    let mut quiet = 0;
    loop {
        let answer = match link.exec(&json!({"command": "status"})) {
            Ok(answer) if answer["ok"] == true => answer,
            Ok(answer) => return Outcome::answer(answer),
            Err(error) => return Outcome::error(error),
        };
        let busy = busy(&answer["result"]);
        quiet = if busy.is_empty() { quiet + 1 } else { 0 };
        let done = quiet >= QUIET_LOOKS;
        if done || started.elapsed() >= timeout || cancelled() {
            return Outcome::json(
                json!({
                    "ok": true,
                    "idle": busy.is_empty(),
                    "busy": busy,
                    "waited_seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                    "status": answer["result"]["status"],
                }),
                false,
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn screenshot(link: &mut dyn Link, mut arguments: Map<String, Value>) -> Outcome {
    arguments.insert("base64".into(), Value::Bool(true));
    let mut answer = match link.exec(&command_body("screenshot", arguments)) {
        Ok(answer) => answer,
        Err(error) => return Outcome::error(error),
    };
    if answer["ok"] != true {
        return Outcome::answer(answer);
    }
    let Some(Value::String(png)) = answer
        .as_object_mut()
        .and_then(|fields| fields.remove("png_base64"))
    else {
        return Outcome::error("the window answered without an image");
    };
    Outcome {
        content: vec![
            json!({"type": "image", "data": png, "mimeType": "image/png"}),
            json!({"type": "text", "text": answer.to_string()}),
        ],
        structured: answer,
        is_error: false,
    }
}
