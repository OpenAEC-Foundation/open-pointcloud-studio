//! The one list of commands of the application. What a command does and which
//! parameters it takes comes from the table of `mcp::tools`; this list gives
//! each its lasting name `group.name`, the words people use for it, and what
//! it touches. The commands every OpenAEC tool has stand first.

use std::sync::OnceLock;

use openaec_command::Command;
use serde_json::json;

/// What a command touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// Nothing: it only reads.
    Reads,
    /// The document: it can be taken back.
    Changes,
    /// A file it writes; the document stays as it is.
    Writes,
    /// The document, and a file it writes.
    Both,
    /// Temporary session state that is not part of the saved document.
    Transient,
    /// The window alone, so it needs the open application.
    Screen,
}
use Touch::{Both, Changes, Reads, Screen, Transient, Writes};

impl Touch {
    /// Whether the change it makes can be taken back.
    pub fn changes(self) -> bool {
        matches!(self, Changes | Both)
    }
}

/// Whether the `path` of a command is a file that it writes. Making a mesh
/// writes one for some of its methods.
pub fn writes(id: &str, touch: Touch) -> bool {
    matches!(touch, Writes | Both) || matches!(id, "mesh.make" | "registration.export")
}

/// The name of a command, the tool that carries it out, what it touches and
/// other words for it.
pub const NAMES: &[(&str, &str, Touch, &str)] = &[
    (
        "scan.open",
        "open",
        Changes,
        "import load add point cloud las laz e57 ply pcd ptx xyz mesh file folder",
    ),
    (
        "scan.remove",
        "remove",
        Changes,
        "close delete take out layer",
    ),
    (
        "scan.setActive",
        "set_active",
        Changes,
        "choose current layer",
    ),
    ("scan.setVisible", "set_visible", Changes, "show hide layer"),
    ("scan.translate", "translate", Changes, "move shift offset"),
    ("scan.scale", "scale", Changes, "resize size units factor"),
    (
        "scan.resetTransform",
        "reset_transform",
        Changes,
        "original position undo move",
    ),
    (
        "scan.thin",
        "thin",
        Changes,
        "decimate reduce subsample percentage fewer points",
    ),
    (
        "scan.buildIndex",
        "build_index",
        Reads,
        "octree speed level of detail",
    ),
    (
        "scan.setAutoIndex",
        "set_auto_index",
        Screen,
        "octree automatic",
    ),
    (
        "scan.merge",
        "merge_visible",
        Writes,
        "combine join layers one file",
    ),
    (
        "scan.export",
        "export",
        Writes,
        "save as las laz e57 ply xyz convert full",
    ),
    (
        "scan.exportSection",
        "export_section",
        Writes,
        "crop clip box save part",
    ),
    (
        "scan.exportSelection",
        "export_selection",
        Writes,
        "save selected points",
    ),
    (
        "scan.exportWithoutSelection",
        "export_minus_selection",
        Writes,
        "save rest without selected points",
    ),
    (
        "scan.exportRecap",
        "export_recap",
        Writes,
        "e57 prepare photos companion",
    ),
    (
        "scan.setClassVisible",
        "set_class_visible",
        Changes,
        "classification ground vegetation building filter",
    ),
    (
        "selection.box",
        "select_world",
        Screen,
        "select points inside region",
    ),
    (
        "selection.pick",
        "pick_screen",
        Screen,
        "select point pixel click",
    ),
    (
        "selection.clear",
        "clear_selection",
        Screen,
        "deselect none",
    ),
    (
        "selection.zoom",
        "zoom_selection",
        Screen,
        "frame fit selected",
    ),
    (
        "selection.cancel",
        "cancel_selection",
        Screen,
        "stop selecting",
    ),
    (
        "section.set",
        "set_section",
        Changes,
        "crop clip box region cut",
    ),
    (
        "section.clear",
        "clear_section",
        Changes,
        "remove crop box whole model",
    ),
    (
        "section.alignToWalls",
        "align_section_to_walls",
        Changes,
        "rotate turn box building direction",
    ),
    (
        "section.setFill",
        "set_section_fill",
        Screen,
        "cap cut colour hatch",
    ),
    (
        "section.exportDrawing",
        "export_drawing",
        Writes,
        "dxf dwg plan 2d cut",
    ),
    (
        "section.previewDrawing",
        "preview_drawing",
        Screen,
        "plan 2d cut look",
    ),
    (
        "section.clearPreview",
        "clear_drawing_preview",
        Screen,
        "hide plan",
    ),
    (
        "section.showPanel",
        "set_section_drawing_panel",
        Screen,
        "controls properties",
    ),
    (
        "measure.set",
        "measure",
        Changes,
        "distance length area surface dimension",
    ),
    (
        "measure.clear",
        "clear_measure",
        Changes,
        "remove distance area",
    ),
    (
        "mesh.make",
        "mesh",
        Changes,
        "surface triangulate reconstruct terrain closed solid",
    ),
    (
        "mesh.export",
        "export_mesh",
        Writes,
        "save obj ply stl glb dxf dwg ifc surface",
    ),
    (
        "mesh.exportTextured",
        "texture_mesh",
        Both,
        "obj photo material uv image",
    ),
    (
        "mesh.showTexture",
        "set_texture_preview",
        Screen,
        "photo material uv",
    ),
    (
        "mesh.setSurfaceSettings",
        "set_surface_settings",
        Transient,
        "options 3d surface",
    ),
    (
        "mesh.setClosedSettings",
        "set_closed_mesh_settings",
        Transient,
        "options watertight voxel",
    ),
    ("mesh.cancel", "cancel_mesh", Screen, "stop"),
    ("mesh.cancelTextured", "cancel_texture_mesh", Screen, "stop"),
    (
        "mesh.showWizard",
        "mesh_wizard",
        Screen,
        "card steps method",
    ),
    (
        "face.detect",
        "detect_faces",
        Changes,
        "planes walls floors ceilings columns pipes find recognise",
    ),
    (
        "face.list",
        "list_faces",
        Reads,
        "planes walls floors areas",
    ),
    (
        "face.export",
        "export_faces",
        Writes,
        "save planes json obj dxf dwg ifc",
    ),
    ("face.clear", "clear_faces", Changes, "remove planes"),
    ("face.select", "select_face", Screen, "highlight plane"),
    (
        "face.setSettings",
        "set_face_settings",
        Transient,
        "options tolerance",
    ),
    ("face.cancel", "cancel_detect_faces", Screen, "stop"),
    (
        "photo.list",
        "list_photos",
        Reads,
        "images panoramas pictures",
    ),
    (
        "photo.colourPoints",
        "colour_from_photos",
        Changes,
        "color rgb paint images",
    ),
    (
        "photo.clearColours",
        "clear_photo_colours",
        Changes,
        "remove color original",
    ),
    (
        "photo.add",
        "add_panorama",
        Screen,
        "image equirectangular 360",
    ),
    (
        "photo.edit",
        "edit_photo",
        Screen,
        "position orientation rename image",
    ),
    ("photo.delete", "delete_photo", Screen, "remove image"),
    (
        "photo.enter",
        "enter_photo",
        Screen,
        "look stand image panorama",
    ),
    ("photo.next", "next_photo", Screen, "forward path"),
    ("photo.previous", "previous_photo", Screen, "back path"),
    (
        "photo.setBlend",
        "photo_blend",
        Screen,
        "opacity transparency overlay",
    ),
    (
        "photo.setCompare",
        "set_photo_compare",
        Screen,
        "split side by side",
    ),
    ("photo.setSplit", "set_photo_split", Screen, "divider ratio"),
    (
        "photo.cancelColour",
        "cancel_colour_from_photos",
        Screen,
        "stop",
    ),
    (
        "registration.setup",
        "registration_setup",
        Screen,
        "align two scans match",
    ),
    (
        "registration.addPair",
        "registration_pair",
        Screen,
        "corresponding points align",
    ),
    (
        "registration.fit",
        "registration_fit",
        Screen,
        "align rigid",
    ),
    (
        "registration.refine",
        "registration_refine",
        Screen,
        "icp align precise",
    ),
    (
        "registration.export",
        "registration_export",
        Screen,
        "save aligned",
    ),
    (
        "registration.setMatrix",
        "registration_set_matrix",
        Screen,
        "load transform",
    ),
    (
        "registration.getMatrix",
        "registration_matrix",
        Screen,
        "read transform residual",
    ),
    ("registration.cancel", "cancel_registration", Screen, "stop"),
    (
        "view.list",
        "list_camera_views",
        Reads,
        "saved cameras viewpoints",
    ),
    (
        "view.save",
        "save_camera_view",
        Changes,
        "camera viewpoint keep",
    ),
    (
        "view.update",
        "update_camera_view",
        Changes,
        "camera viewpoint overwrite",
    ),
    ("view.rename", "rename_camera_view", Changes, "name camera"),
    (
        "view.delete",
        "delete_camera_view",
        Changes,
        "remove camera",
    ),
    (
        "view.restore",
        "restore_camera_view",
        Screen,
        "go to camera viewpoint",
    ),
    (
        "view.duplicate",
        "duplicate_view",
        Changes,
        "copy camera drawing sheet",
    ),
    (
        "view.lock",
        "lock_view",
        Changes,
        "protect freeze read only",
    ),
    ("view.unlock", "unlock_view", Changes, "allow changes"),
    (
        "view.exportBcf",
        "export_bcf",
        Writes,
        "issues bim collaboration viewpoints",
    ),
    (
        "annotation.addNote",
        "add_note",
        Changes,
        "text comment remark",
    ),
    ("annotation.addLine", "add_line", Changes, "arrow draw"),
    (
        "annotation.delete",
        "delete_annotation",
        Changes,
        "remove note line dimension",
    ),
    (
        "annotation.addToDrawing",
        "annotate_drawing",
        Changes,
        "text dimension leader line plan",
    ),
    (
        "annotation.addToSheet",
        "annotate_sheet",
        Changes,
        "text line paper",
    ),
    (
        "annotation.setTool",
        "set_annotation_tool",
        Screen,
        "note line pointer",
    ),
    ("annotation.click", "annotate_screen", Screen, "pixel place"),
    (
        "annotation.submitNote",
        "submit_note",
        Screen,
        "text finish",
    ),
    (
        "drawing.create",
        "create_drawing",
        Changes,
        "plan elevation section 2d floor",
    ),
    (
        "drawing.list",
        "list_drawings",
        Reads,
        "plans elevations sections",
    ),
    ("drawing.delete", "delete_drawing", Changes, "remove plan"),
    (
        "drawing.setCrop",
        "set_sheet_crop",
        Changes,
        "region bounds plan",
    ),
    (
        "drawing.export",
        "export_drawing_file",
        Writes,
        "dxf dwg cad save plan",
    ),
    ("drawing.show", "show_drawing", Screen, "open plan look"),
    ("drawing.showView", "drawing_view", Screen, "2d switch"),
    (
        "drawing.openFile",
        "open_drawing",
        Screen,
        "dxf dwg read cad",
    ),
    (
        "drawing.zoomExtents",
        "drawing_zoom_extents",
        Screen,
        "fit whole",
    ),
    (
        "drawing.setLayer",
        "set_drawing_layer",
        Screen,
        "visible hide",
    ),
    (
        "drawing.openInCad",
        "open_in_cad_viewer",
        Screen,
        "dxf dwg program",
    ),
    (
        "drawing.selectCrop",
        "select_crop_region",
        Screen,
        "region outline",
    ),
    (
        "drawing.dragCrop",
        "drag_crop_handle",
        Screen,
        "region handle",
    ),
    ("drawing.rotateCrop", "rotate_crop", Screen, "turn region"),
    ("drawing.cancel", "cancel_drawing", Screen, "stop"),
    ("sheet.list", "list_sheets", Reads, "paper layouts pages"),
    (
        "sheet.create",
        "create_sheet",
        Changes,
        "new paper page layout a3 a4",
    ),
    (
        "sheet.update",
        "update_sheet",
        Changes,
        "title block number name paper",
    ),
    ("sheet.duplicate", "duplicate_sheet", Changes, "copy page"),
    ("sheet.delete", "delete_sheet", Changes, "remove page"),
    (
        "sheet.placeView",
        "place_view",
        Changes,
        "add drawing viewport paper",
    ),
    (
        "sheet.updateViewport",
        "update_viewport",
        Changes,
        "move scale drawing paper",
    ),
    (
        "sheet.removeViewport",
        "remove_viewport",
        Changes,
        "take off drawing",
    ),
    (
        "sheet.exportPdf",
        "export_sheet_pdf",
        Writes,
        "print page save",
    ),
    ("sheet.show", "show_sheet", Screen, "open page"),
    (
        "building.download",
        "bag3d",
        Both,
        "3d bag netherlands register houses",
    ),
    ("building.cancel", "cancel_bag3d", Screen, "stop download"),
    (
        "camera.setPreset",
        "camera",
        Screen,
        "top front left isometric direction",
    ),
    ("camera.set", "set_camera", Screen, "yaw pitch zoom"),
    ("camera.orbit", "orbit", Screen, "turn rotate"),
    (
        "camera.pickOrbitPoint",
        "pick_orbit_point",
        Screen,
        "centre pivot",
    ),
    ("camera.zoomAll", "zoom_all", Screen, "fit extents whole"),
    (
        "camera.fitStations",
        "fit_scan_poses",
        Screen,
        "scanner positions frame",
    ),
    (
        "camera.showStations",
        "set_scan_poses_visible",
        Screen,
        "scanner positions markers",
    ),
    (
        "camera.openPanorama",
        "open_panorama",
        Screen,
        "station photo stand",
    ),
    ("camera.setPanorama", "set_panorama", Screen, "look turn"),
    ("camera.walk", "walk", Screen, "first person"),
    (
        "camera.closePanorama",
        "close_panorama",
        Screen,
        "leave orbit",
    ),
    (
        "display.setTheme",
        "set_theme",
        Screen,
        "dark light colours",
    ),
    (
        "display.setLanguage",
        "set_language",
        Screen,
        "dutch english translation",
    ),
    ("display.setRibbonTab", "set_ribbon_tab", Screen, "toolbar"),
    (
        "display.setColour",
        "set_color",
        Screen,
        "rgb elevation height intensity class",
    ),
    (
        "display.setPointSize",
        "set_point_size",
        Screen,
        "bigger smaller",
    ),
    (
        "display.setEyeDome",
        "set_eye_dome",
        Screen,
        "shading depth",
    ),
    (
        "display.setEyeDomeStrength",
        "set_eye_dome_strength",
        Screen,
        "shading depth",
    ),
    (
        "display.setBudget",
        "set_budget",
        Screen,
        "number of points speed",
    ),
    (
        "display.setBrowserGroup",
        "set_browser_group",
        Screen,
        "collapse expand tree",
    ),
    ("tab.list", "list_tabs", Screen, "documents open"),
    ("tab.show", "show_tab", Screen, "switch document"),
    ("tab.close", "close_tab", Screen, "document"),
    ("tab.tearOff", "tear_off_tab", Screen, "own window"),
    ("pane.list", "list_panes", Screen, "split layout"),
    ("pane.split", "split_pane", Screen, "side by side"),
    ("pane.setLinked", "set_pane_linked", Screen, "sync camera"),
    ("pane.dockWindow", "dock_pane_window", Screen, "back main"),
    (
        "wizard.show",
        "mesh_to_plans_view",
        Screen,
        "pointcloud to drawing plans",
    ),
    (
        "wizard.act",
        "mesh_to_plans_action",
        Screen,
        "step button next",
    ),
    (
        "wizard.setLevel",
        "mesh_to_plans_level",
        Screen,
        "floor storey height",
    ),
    (
        "extension.list",
        "list_extensions",
        Screen,
        "plugins addons",
    ),
    (
        "extension.setEnabled",
        "set_extension_enabled",
        Screen,
        "plugin on off",
    ),
    (
        "extension.install",
        "install_extension",
        Screen,
        "plugin add",
    ),
    ("extension.run", "run_extension", Screen, "plugin start"),
    ("extension.stop", "stop_extension", Screen, "plugin end"),
    ("app.showMessage", "show_message", Screen, "status bar"),
    (
        "app.reportProgress",
        "report_progress",
        Screen,
        "status bar",
    ),
    ("app.choosePath", "choose_path", Screen, "dialog file ask"),
    ("app.context", "context", Screen, "state"),
    ("app.showFileView", "file_view", Screen, "menu page"),
    ("job.get", "job", Screen, "background progress"),
    ("job.wait", "wait_for_job", Screen, "background finish"),
    (
        "job.waitUntilIdle",
        "wait_until_idle",
        Screen,
        "background finish ready",
    ),
    ("scan.cancelOpen", "cancel_import", Screen, "stop reading"),
    ("scan.cancelScale", "cancel_scale", Screen, "stop"),
    ("scan.cancelIndex", "cancel_index", Screen, "stop octree"),
    ("scan.cancelMerge", "cancel_merge", Screen, "stop"),
];

/// The tools that are no command: what they do has one of the names every
/// OpenAEC tool gives it, or is about choosing a window, which the command
/// line does by itself. Deleting the selected points goes with the selection,
/// which only the window has.
#[cfg(test)]
pub const OTHERS: &[&str] = &[
    "status",
    "save_project",
    "screenshot",
    "undo_delete",
    "redo_delete",
    "delete_selection",
    "list_instances",
    "select_instance",
    "start_instance",
];

/// The tool and the touch of a command of this application.
pub fn entry(id: &str) -> Option<(&'static str, Touch)> {
    NAMES
        .iter()
        .find(|(name, ..)| *name == id)
        .map(|(_, tool, touch, _)| (*tool, *touch))
}

/// Every command.
pub fn commands() -> &'static [Command] {
    static COMMANDS: OnceLock<Vec<Command>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let path = |text: &str| json!({"type": "string", "description": text});
        let discard = json!({"type": "boolean", "description": "Drop unsaved changes of the open project"});
        let overwrite = json!({"type": "boolean", "description": "Replace the file when it is there already"});
        let mut commands = vec![
            Command::new("document.inspect", "Reads the open project: its file, whether it has unsaved changes, the scans with their point counts, place and bounds, and what is set and made of them.")
                .keywords(&["status", "state", "info", "read", "project", "scans"]),
            Command::new("document.preview", "Draws the open scans seen from above as an SVG image, from a sample of their points.")
                .keywords(&["image", "picture", "plan", "look", "top"]),
            Command::new("file.new", "Starts an empty project; the files on disk stay as they are.")
                .param("discard", discard.clone())
                .changes()
                .keywords(&["empty", "clear", "start", "close"]),
            Command::new("file.open", "Opens a project: an .ifcx file that names its scans. scan.open adds a point cloud to the open project.")
                .required("path", path("The .ifcx file"))
                .param("discard", discard)
                .changes()
                .keywords(&["load", "read", "project", "ifcx"]),
            Command::new("file.save", "Saves the project as .ifcx, in its own file or, with path, in a new one. A new file lies beside or above the scans it names. What others wrote in the file stays.")
                .param("path", path("The .ifcx file; needed the first time"))
                .param("overwrite", overwrite.clone())
                .changes()
                .keywords(&["write", "store", "keep", "document", "ifcx"]),
            Command::new("edit.undo", "Takes back the latest change of the project.")
                .changes()
                .keywords(&["back", "revert", "mistake"]),
            Command::new("edit.redo", "Does again what edit.undo took back.")
                .changes()
                .keywords(&["again", "forward"]),
            Command::new("points.delete", "Hides the selected points; the scan file itself is not changed.")
                .needs_app()
                .changes()
                .keywords(&["remove", "clean", "erase", "selection"]),
            Command::new("app.folders", "Tells which folders an assistant may read from and write to.")
                .keywords(&["directory", "allowed", "access"]),
            Command::new("app.screenshot", "Gives a picture of the 3D view of the window.")
                .needs_app()
                .keywords(&["image", "capture", "png"]),
        ];
        for (id, tool, touch, words) in NAMES {
            let tool = crate::mcp::find_tool(tool).expect("every command has a tool");
            let mut command = Command::new(id, tool.description);
            command.params = tool.schema.clone();
            // A command answers when it is done, so there is nothing to wait for.
            if let Some(fields) = command.params["properties"].as_object_mut() {
                fields.remove("wait_seconds");
            }
            if writes(id, *touch) {
                command.params["properties"]["overwrite"] = overwrite.clone();
            }
            command.changes = !matches!(touch, Reads | Screen | Transient);
            command.needs_app = *touch == Screen;
            commands.push(command.keywords(&words.split(' ').collect::<Vec<_>>()));
        }
        commands
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_tool_is_a_command_once() {
        let mut ids = HashSet::new();
        for command in commands() {
            assert!(ids.insert(&command.id), "{} is there twice", command.id);
            assert!(!command.keywords.is_empty(), "{}", command.id);
            assert_eq!(
                command.params["additionalProperties"], false,
                "{}",
                command.id
            );
        }
        let named: Vec<&str> = NAMES.iter().map(|(_, tool, ..)| *tool).collect();
        for tool in crate::mcp::all_tools() {
            let count = named.iter().filter(|name| **name == tool.name).count();
            assert_eq!(
                count,
                usize::from(!OTHERS.contains(&tool.name)),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn a_question_in_plain_words_finds_the_command() {
        for (words, id) in [
            ("save the document in a file", "file.save"),
            ("detect walls and floors", "face.detect"),
            ("reduce the number of points", "scan.thin"),
        ] {
            let found = openaec_command::list(commands(), words);
            assert!(
                found.iter().take(3).any(|command| command.id == id),
                "{words}"
            );
        }
    }
}
