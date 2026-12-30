use std::fs;
use std::sync::Arc;

use pointcloud_core::{Bounds, OrientedBox, StraightLineOptions};

use super::document::with_schema;
use super::*;
use crate::camera_views::{Annotation, ViewFrame, WalkCamera};
use crate::cloud_transform::CloudTransform;
use crate::drawing_notes::DrawingNote;
use crate::layouts::{Paper, PaperNote, PlacedKind, Viewport};
use crate::measure::{MeasureMode, Measurement};
use crate::native_api::{ApiCommand, ApiRequest};
use crate::sheet_dialog::SheetKind;
use crate::ColorMode;
use pointcloud_core::{DrawingRequest, DrawingView};

/// A folder with a project in the making and a folder for what the computer
/// of each user keeps.
struct Desk {
    folder: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let desk = Self {
            folder: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(desk.at("scans")).unwrap();
        fs::write(desk.at("scans/hall.xyz"), "0 0 0\n12 0 0\n12 8 0\n0 8 3\n").unwrap();
        fs::write(desk.at("roof.xyz"), "0 0 3\n12 0 3\n12 8 6\n").unwrap();
        desk
    }

    fn at(&self, name: &str) -> PathBuf {
        name.split('/')
            .fold(self.folder.path().to_path_buf(), |path, part| {
                path.join(part)
            })
    }

    fn project(&self) -> PathBuf {
        self.at("survey.ifcx")
    }

    fn text(&self) -> String {
        fs::read_to_string(self.project()).unwrap()
    }

    /// The window of a user, who has a computer of their own.
    fn user(&self, name: &str) -> Studio {
        camera_views::use_test_directory(&self.at(name));
        Studio::default()
    }
}

fn load(studio: &mut Studio, path: &Path) {
    let cloud = Arc::new(pointcloud_core::open(path, 10).unwrap());
    let _ = studio.update(Message::Loaded(Ok(cloud)));
}

/// What the worker thread of a save does, and its answer.
fn save(studio: &mut Studio, path: &Path) -> Result<bool, String> {
    let (document, notes) = studio.project_document()?;
    let beside = studio.project_beside(&document);
    let result = file::save(
        path,
        document,
        studio.project_section(),
        studio.project.open.clone(),
        studio.project.checksums.clone(),
        &beside,
        false,
    );
    let answer = result
        .as_ref()
        .map(|saved| saved.written)
        .map_err(Clone::clone);
    let _ = studio.update(Message::Project(ProjectAction::Saved(
        result.map(Box::new),
        notes,
        None,
    )));
    answer
}

/// Open a project as the window does, with its scans loaded.
fn open(studio: &mut Studio, path: &Path) -> Result<(), String> {
    let loaded = file::open(path, Checksums::new())?;
    let _ = studio.update(Message::Project(ProjectAction::Opened(
        Ok(Box::new(loaded)),
        None,
    )));
    if !studio
        .project
        .open
        .as_ref()
        .is_some_and(|open| open.path == path)
    {
        return Err(studio.status.clone());
    }
    // The tasks of the window do not run in a test.
    studio.imports.clear();
    for scan in studio.project.waiting.clone() {
        load(studio, &scan.path);
    }
    assert!(studio.project.waiting.is_empty(), "{}", studio.status);
    Ok(())
}

fn guid(last: u32) -> String {
    format!("5f0c1a9e-2b7d-4c3e-8f10-{last:012x}")
}

/// Everything a project can hold, with values that do not end neatly.
fn fill(studio: &mut Studio, desk: &Desk) {
    load(studio, &desk.at("scans/hall.xyz"));
    load(studio, &desk.at("roof.xyz"));
    studio.clouds[1].transform = CloudTransform {
        scale: [1.1, 1.1, 1.1],
        offset: [0.1 + 0.2, -7.0, 1.0 / 3.0],
    };
    studio.clouds[1].visible = false;
    let hall = camera_views::source_key(&studio.clouds[0].cloud.path);
    let roof = camera_views::source_key(&studio.clouds[1].cloud.path);
    let turned = SectionBox {
        enabled: true,
        min: [1.0, 1.0 / 3.0, 0.0],
        max: [7.7, 5.0, 2.9],
        rotation: 22.5,
    };
    let mut view = SavedView::camera(hall.clone(), "Entrance", -0.8, 0.6, 3.1, [12.3, -4.0]);
    view.guid = guid(1);
    view.created = 1_798_000_000;
    view.walk = Some(WalkCamera {
        eye: [1.2, 3.4, 1.7],
        yaw: 0.3,
        pitch: -0.1,
        field_of_view: 1.2,
    });
    view.frame = Some(ViewFrame {
        scene_min: [0.0; 3],
        scene_max: [12.0, 8.0, 3.3],
        viewport: [1600.0, 900.5],
    });
    view.section = Some(turned);
    view.color_mode = Some(ColorMode::Elevation);
    view.annotations = vec![
        Annotation::Note {
            point: [1.0, 2.0, 0.7],
            text: "Scheur in de latei – \"nazien\"".into(),
            guid: guid(2),
            created: 1_798_000_100,
        },
        Annotation::Line {
            from: [0.0; 3],
            to: [1.0, 0.1, 0.2],
        },
    ];
    view.locked = true;
    let mut plain = SavedView::camera(roof.clone(), "Roof", 0.0, 1.5, 1.0, [0.0, 0.0]);
    plain.guid = guid(3);
    studio.views.list = vec![view, plain];

    let mut request = DrawingRequest::for_view(DrawingView::Plan);
    request.straight_lines = Some(StraightLineOptions {
        tolerance: 0.013,
        min_length: 0.4,
    });
    let mut drawing = SavedDrawing::new(
        "Ground floor",
        SheetKind::Plan,
        OrientedBox::new(
            Bounds {
                min: [0.1, 0.0, 0.0],
                max: [12.0, 8.0, 3.0],
            },
            -33.3,
        ),
        &request,
        vec![hall, roof],
    );
    drawing.guid = guid(4);
    drawing.scale = Some(50.0);
    drawing.annotations = vec![
        DrawingNote::Text {
            id: guid(5),
            at: [1.0, 1.0, 0.0],
            height: 2.5,
            value: "Hal".into(),
        },
        DrawingNote::Dimension {
            id: guid(6),
            from: [0.0; 3],
            to: [4.0, 0.0, 0.0],
            offset: 0.5,
            height: 2.5,
            text: None,
        },
        DrawingNote::Leader {
            id: guid(7),
            from: [0.0; 3],
            to: [1.0, 1.0, 0.0],
            height: 3.5,
            value: "kolom".into(),
        },
        DrawingNote::Line {
            id: guid(8),
            from: [0.0; 3],
            to: [2.0, 2.0, 0.0],
        },
    ];
    studio.drawing_view.saved = vec![drawing];

    let mut sheet = Layout::new("A-01", "Overview", Paper::A3, true);
    sheet.guid = guid(9);
    sheet.project = "Hall".into();
    sheet.drawn_by = "MV".into();
    sheet.viewports = [(PlacedKind::View, guid(1)), (PlacedKind::Drawing, guid(4))]
        .into_iter()
        .zip(10..)
        .map(|((kind, target), id)| Viewport {
            id: guid(id),
            kind,
            guid: target,
            centre: [100.5, 90.0],
            size: [120.0, 80.25],
            scale: 50.0,
            title: (id == 10).then(|| "Entrance hall".into()),
            name: "Entrance".into(),
            locked: id == 11,
        })
        .collect();
    sheet.notes = vec![
        PaperNote::Text {
            id: guid(20),
            at: [30.0, 40.0],
            height: 3.5,
            value: "Concept".into(),
        },
        PaperNote::Line {
            id: guid(21),
            from: [10.0, 10.0],
            to: [50.0, 10.5],
        },
    ];
    studio.layouts.list = vec![sheet];
    studio.apply_section(SectionBox {
        rotation: 0.0,
        min: [1.0, 1.0 / 3.0, 0.5],
        max: [7.7, 5.0, 2.9],
        enabled: true,
    });
    studio.measure.current = Some(Measurement {
        mode: MeasureMode::Area,
        points: vec![[0.0; 3], [4.0, 0.0, 0.1], [4.0, 3.3, 0.0]],
        finished: true,
    });
}

#[test]
fn everything_comes_back_on_another_computer() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    assert_eq!(
        save(&mut first, &desk.project()),
        Ok(true),
        "{}",
        first.status
    );
    let text = desk.text();
    assert!(text.contains("scans/hall.xyz") && !text.contains("first"));
    keep_for_check("everything.ifcx", &text);

    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    let (was, is) = (
        &first.project.open.as_ref().unwrap().document,
        &second.project.open.as_ref().unwrap().document,
    );
    assert_eq!(was.scans, is.scans);
    assert_eq!(was.drawings, is.drawings);
    assert_eq!(was.sheets, is.sheets);
    assert_eq!(was.section, is.section);
    assert_eq!(was.measurement, is.measurement);
    assert_eq!(second.clouds[1].transform, first.clouds[1].transform);
    assert!(!second.clouds[1].visible && second.clouds[0].visible);
    let mut views = second.views.list.clone();
    for (view, was) in views.iter_mut().zip(&first.views.list) {
        view.snapshot_due = was.snapshot_due;
    }
    assert_eq!(views, first.views.list);
    assert_eq!(second.drawing_view.saved, first.drawing_view.saved);
    assert_eq!(second.layouts.list, first.layouts.list);
    assert_eq!(second.measure.current, first.measure.current);
    assert_eq!(second.measure.mode, None);

    // Opening and saving changes no byte, nor does saving again.
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);
    camera_views::use_test_directory(&desk.at("first"));
    assert_eq!(save(&mut first, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);
}

#[test]
fn a_file_names_the_schema_and_carries_only_the_definitions_it_uses() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    load(&mut studio, &desk.at("roof.xyz"));
    save(&mut studio, &desk.project()).unwrap();
    let file: Value = serde_json::from_str(&desk.text()).unwrap();
    let schemas: Vec<&String> = file["schemas"].as_object().unwrap().keys().collect();
    assert_eq!(schemas, ["openaec::pointcloud::scan"]);
    assert_eq!(
        document::schema_version(&file["imports"]).as_deref(),
        Some(SCHEMA_VERSION)
    );
    assert!(file["header"].get("openaecSchema").is_none());
    assert_eq!(studio.project.value()["schema"], SCHEMA_VERSION);
    // Another version of the schema stays the one the file names.
    let other = json!([{"uri": "https://github.com/OpenAEC-Foundation/ifcx-schema/releases/download/v2026.40.0/openaec.ifcx"}]);
    assert_eq!(with_schema(&other), other);
    let mut names: Vec<&str> = file["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["path"].as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 2);
}

/// Keep a file for the checks outside this application, of the shared rules
/// on saving and of the shared schema, when a folder for it is given.
fn keep_for_check(name: &str, text: &str) {
    if let Some(folder) = std::env::var_os("IFCX_CHECK_FOLDER") {
        fs::write(PathBuf::from(folder).join(name), text).unwrap();
    }
}

/// A project of one scan in the file of several tools.
fn shared(desk: &Desk) -> String {
    let mut studio = desk.user("maker");
    load(&mut studio, &desk.at("roof.xyz"));
    save(&mut studio, &desk.project()).unwrap();
    let ours: Value = serde_json::from_str(&desk.text()).unwrap();
    let nodes: Vec<String> = ours["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    let text = include_str!("shared.ifcx").replacen(
        "\"data\": [",
        &format!("\"data\": [\n    {},", nodes.join(",\n    ")),
        1,
    );
    fs::write(desk.project(), &text).unwrap();
    text
}

#[test]
fn data_of_other_tools_stays_to_the_last_digit() {
    let desk = Desk::new();
    let text = shared(&desk);
    let mut studio = desk.user("first");
    open(&mut studio, &desk.project()).unwrap();
    assert_eq!(save(&mut studio, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);

    studio.clouds[0].visible = false;
    let source = camera_views::source_key(&studio.clouds[0].cloud.path);
    studio.views.list.push(SavedView::camera(
        source,
        "Ridge",
        0.1,
        0.2,
        1.0,
        [0.0, 0.0],
    ));
    assert_eq!(save(&mut studio, &desk.project()), Ok(true));
    let saved = desk.text();
    for kept in [
        "9007199254740993123",
        "0.1234567890123456789012345",
        "a field of the file that we do not know",
        "\"openaecSchema\"",
        "https://example.org/a.ifcx",
        "of a newer version",
        "the same path twice",
        "acmeField",
        "Ridge",
        "invisible",
    ] {
        assert!(saved.contains(kept), "{kept} is gone");
    }
    keep_for_check("before.ifcx", &text);
    keep_for_check("after.ifcx", &saved);
}

#[test]
fn a_byte_order_mark_and_line_endings_stay() {
    let desk = Desk::new();
    let text = format!(
        "\u{feff}{}",
        shared(&desk).replace("\r\n", "\n").replace('\n', "\r\n")
    );
    fs::write(desk.project(), &text).unwrap();
    let mut studio = desk.user("first");
    open(&mut studio, &desk.project()).unwrap();
    assert_eq!(save(&mut studio, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);
    studio.clouds[0].visible = false;
    assert_eq!(save(&mut studio, &desk.project()), Ok(true));
    assert!(desk.text().starts_with('\u{feff}'));
}

#[test]
fn changes_of_two_people_are_both_kept_and_a_clash_is_refused() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    save(&mut first, &desk.project()).unwrap();
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();

    camera_views::use_test_directory(&desk.at("first"));
    first.views.list[0].zoom = 9.0;
    save(&mut first, &desk.project()).unwrap();
    camera_views::use_test_directory(&desk.at("second"));
    second.layouts.list[0].name = "Survey".into();
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(second.status.contains("someone else"), "{}", second.status);
    let both = file::open(&desk.project(), Checksums::new())
        .unwrap()
        .open
        .document;
    assert_eq!(
        both.views.iter().find(|v| v.guid == guid(1)).unwrap().zoom,
        9.0
    );
    assert_eq!(both.sheets[0].name, "Survey");

    // The second did not see the new zoom, and changes the same view.
    second.views.list[0].zoom = 2.0;
    let before = desk.text();
    let error = save(&mut second, &desk.project()).unwrap_err();
    assert!(error.contains("Someone else changed"), "{error}");
    assert_eq!(desk.text(), before);
}

#[test]
fn a_newer_project_updates_this_computer_and_keeps_what_was_changed_here() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    save(&mut first, &desk.project()).unwrap();
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    drop(second);

    // The first deletes a view, changes another and the sheet.
    camera_views::use_test_directory(&desk.at("first"));
    first.views.list.remove(1);
    first.views.list[0].zoom = 9.0;
    first.layouts.list[0].number = "A-02".into();
    save(&mut first, &desk.project()).unwrap();

    // The second had changed the sheet, without saving the project.
    let mut second = desk.user("second");
    second.layouts.list[0].number = "B-01".into();
    crate::layouts::model::save(&second.layouts.list).unwrap();
    open(&mut second, &desk.project()).unwrap();
    assert_eq!(second.views.list.len(), 1);
    assert_eq!(second.views.list[0].zoom, 9.0);
    let numbers: Vec<_> = second
        .layouts
        .list
        .iter()
        .map(|sheet| (sheet.number.as_str(), sheet.guid == guid(9)))
        .collect();
    assert_eq!(numbers, [("A-02", true), ("B-01", false)]);
}

#[test]
fn what_a_project_cannot_hold_is_refused_or_named() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    assert!(studio
        .project_document()
        .unwrap_err()
        .contains("open a scan"));
    fill(&mut studio, &desk);

    // Outside the folder of the project.
    let deeper = desk.at("scans/survey.ifcx");
    let error = save(&mut studio, &deeper).unwrap_err();
    assert!(error.contains("roof.xyz lies outside"), "{error}");
    assert!(!deeper.exists());

    // Another file is never replaced.
    fs::write(desk.project(), "someone's").unwrap();
    assert!(save(&mut studio, &desk.project())
        .unwrap_err()
        .contains("exists already"));
    assert_eq!(desk.text(), "someone's");
    fs::remove_file(desk.project()).unwrap();
    save(&mut studio, &desk.project()).unwrap();

    // The drawing of the project needs both scans.
    let _ = studio.remove_clouds(vec![1]);
    let error = studio.project_document().unwrap_err();
    assert!(error.contains("Ground floor"), "{error}");
    studio.drawing_view.saved.clear();
    let (document, notes) = studio.project_document().unwrap();
    assert_eq!((document.scans.len(), document.views.len()), (1, 1));
    assert!(notes.iter().any(|note| note.contains("closed scans")));

    // A mask that an undo left empty is no deletion.
    let mask = crate::selection::DeletionMask::new(4).unwrap();
    studio.clouds[0].deleted = Some(Arc::new(mask));
    let (document, _) = studio.project_document().unwrap();
    assert!(document.scans[0].deletions.is_none());
}

/// A mask of a scan of `total` points in which `gone` are deleted.
fn deleted(total: u64, gone: &[u64]) -> Arc<crate::selection::DeletionMask> {
    let mut bytes = crate::selection::DeletionMask::new(total)
        .unwrap()
        .to_file(total);
    for ordinal in gone {
        bytes[16 + (ordinal / 8) as usize] |= 1 << (ordinal % 8);
    }
    Arc::new(crate::selection::DeletionMask::from_file(&bytes).unwrap().0)
}

#[test]
fn deleted_points_are_kept_beside_the_project_and_come_back() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    first.clouds[0].deleted = Some(deleted(4, &[1, 3]));
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let key = "openaec::pointcloud::scan";
    let file: Value = serde_json::from_str(&desk.text()).unwrap();
    let scan = file["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["attributes"][key]["deletedPoints"] == 2)
        .expect("the scan names its deleted points");
    let name = scan["attributes"][key]["deletionsPath"].as_str().unwrap();
    let mask = desk.at(name);
    assert!(mask.is_file(), "{name}");
    let before = desk.text();
    assert_eq!(save(&mut first, &desk.project()), Ok(false));
    assert_eq!(desk.text(), before);

    // On another computer the same points are gone, and no others.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    let hall = second.clouds[0].deleted.clone().expect("a mask");
    assert_eq!(second.clouds[0].deleted_count(), 2);
    assert_eq!(
        (0..4).map(|point| hall.contains(point)).collect::<Vec<_>>(),
        [false, true, false, true]
    );
    assert_eq!(second.clouds[1].deleted_count(), 0);
    assert_eq!(save(&mut second, &desk.project()), Ok(false));

    // A workspace without a project does not lose its deletions to one.
    let mut third = desk.user("third");
    load(&mut third, &desk.at("scans/hall.xyz"));
    third.clouds[0].deleted = Some(deleted(4, &[0]));
    assert!(open(&mut third, &desk.project())
        .unwrap_err()
        .contains("points were deleted in hall.xyz"));
    assert_eq!(third.clouds[0].deleted_count(), 1);

    // A mask that is damaged or gone: the project does not open.
    let good = fs::read(&mask).unwrap();
    let mut other = good.clone();
    other[16] ^= 1;
    for bad in [Some(other), Some(good[..17].to_vec()), None] {
        match bad {
            Some(bytes) => fs::write(&mask, bytes).unwrap(),
            None => fs::remove_file(&mask).unwrap(),
        }
        let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
        assert!(
            error.contains("the deleted points of scans/hall.xyz"),
            "{error}"
        );
    }
    // Saving puts it back.
    first.clouds[1].visible = true;
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    assert_eq!(fs::read(&mask).unwrap(), good);

    // Other points deleted: a new file, and the old one goes.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    second.clouds[0].deleted = Some(deleted(4, &[2]));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!mask.exists());
    // With the deletion undone the project names none.
    second.clouds[0].deleted = None;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!desk.text().contains(".deleted"));
    let left: Vec<_> = fs::read_dir(desk.folder.path())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.ends_with(".deleted"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // A mask for another number of points closes the project again.
    let mut fifth = desk.user("fifth");
    load(&mut fifth, &desk.at("scans/hall.xyz"));
    load(&mut fifth, &desk.at("roof.xyz"));
    let mut loaded = file::open(&desk.project(), Checksums::new()).unwrap();
    let id = loaded.open.document.scans[0].id.clone();
    loaded.masks.insert(id, (5, deleted(5, &[4])));
    let _ = fifth.update(Message::Project(ProjectAction::Opened(
        Ok(Box::new(loaded)),
        None,
    )));
    let _ = fifth.settle_project();
    assert!(fifth.project.open.is_none());
    assert!(
        fifth.status.contains("another number of points"),
        "{}",
        fifth.status
    );
    assert_eq!(fifth.clouds[0].deleted_count(), 0);
}

#[test]
fn a_disabled_section_keeps_its_shape_and_can_be_switched_on_again() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    load(&mut first, &desk.at("scans/hall.xyz"));
    let plain = desk.at("plain.ifcx");
    save(&mut first, &plain).unwrap();
    let _ = first.update(Message::SetSectionEnabled(true));
    let _ = first.update(Message::SectionMin(0, 25.0));
    let _ = first.update(Message::SectionMax(1, 75.0));
    let _ = first.update(Message::SectionRotationInput("22.5".into()));
    let _ = first.update(Message::ApplySectionRotation);
    let shape = first.section_state().unwrap();
    assert_eq!(shape.rotation, 22.5);
    let _ = first.update(Message::SetSectionEnabled(false));
    save(&mut first, &desk.project()).unwrap();
    let bytes = desk.text();

    let mut untitled = desk.user("untitled");
    load(&mut untitled, &desk.at("scans/hall.xyz"));
    let _ = untitled.update(Message::SetSectionEnabled(true));
    let _ = untitled.update(Message::SectionMax(1, 50.0));
    let _ = untitled.update(Message::SetSectionEnabled(false));
    assert!(open(&mut untitled, &plain)
        .unwrap_err()
        .contains("section box"));
    assert_eq!(untitled.section_max_percent[1], 50.0);
    let _ = untitled.file_action(crate::file_view::FileAction::NewWorkspace);
    load(&mut untitled, &desk.at("scans/hall.xyz"));
    assert!(untitled.project_section().is_none());

    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    assert!(!second.section_enabled);
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    assert_eq!(desk.text(), bytes);
    let _ = second.update(Message::SetSectionEnabled(true));
    let restored = second.section_state().unwrap();
    assert_eq!(restored.rotation, shape.rotation);
    for axis in 0..3 {
        assert!((restored.min[axis] - shape.min[axis]).abs() < 1e-8);
        assert!((restored.max[axis] - shape.max[axis]).abs() < 1e-8);
    }

    // A project with no section must not inherit the previous project's box.
    let _ = second.update(Message::SetSectionEnabled(false));
    open(&mut second, &plain).unwrap();
    assert!(!second.section_enabled);
    let _ = second.update(Message::SetSectionEnabled(true));
    let full = second.section_state().unwrap();
    assert_eq!(
        (full.rotation, full.min, full.max),
        (0.0, [0.0; 3], [12.0, 8.0, 3.0])
    );
}

#[test]
fn classification_filters_round_trip_and_old_projects_show_all_classes() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    load(&mut first, &desk.at("scans/hall.xyz"));
    load(&mut first, &desk.at("roof.xyz"));
    let plain = desk.at("plain.ifcx");
    save(&mut first, &plain).unwrap();
    let codes = [0, 2, 63, 64, 127, 128, 191, 192, 255];
    for code in codes {
        let _ = first.update(Message::FilterClass(code, false));
    }
    save(&mut first, &desk.project()).unwrap();
    let original = desk.text();
    let key = "openaec::pointcloud::scan";
    let file: Value = serde_json::from_str(&original).unwrap();
    for node in &file["data"].as_array().unwrap()[1..] {
        assert_eq!(node["attributes"][key]["hiddenClasses"], json!(codes));
    }

    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    assert_eq!(
        second.class_visibility.hidden_codes().collect::<Vec<_>>(),
        codes
    );
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    assert_eq!(desk.text(), original);
    let _ = second.update(Message::FilterClass(255, true));
    assert!(open(&mut second, &plain).unwrap_err().contains("changes"));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    open(&mut second, &plain).unwrap();
    assert_eq!(second.class_visibility, Default::default());
    assert_eq!(save(&mut second, &plain), Ok(false));

    let mut fresh = desk.user("third");
    load(&mut fresh, &desk.at("scans/hall.xyz"));
    let _ = fresh.update(Message::FilterClass(2, false));
    assert!(open(&mut fresh, &plain)
        .unwrap_err()
        .contains("classification"));
    assert!(!fresh.class_visibility.allows(Some(2)));
    let _ = fresh.file_action(crate::file_view::FileAction::NewWorkspace);
    assert_eq!(fresh.class_visibility, Default::default());

    let mut mixed = file.clone();
    mixed["data"][1]["attributes"][key]["hiddenClasses"] = json!([6]);
    let bytes = serde_json::to_vec(&mixed).unwrap();
    fs::write(desk.project(), &bytes).unwrap();
    assert!(open(&mut fresh, &desk.project())
        .unwrap_err()
        .contains("different classification filter"));
    assert_eq!(fs::read(desk.project()).unwrap(), bytes);

    let mut invalid = file;
    invalid["data"][1]["attributes"][key]["hiddenClasses"] = json!([256]);
    let bytes = serde_json::to_vec(&invalid).unwrap();
    fs::write(desk.project(), &bytes).unwrap();
    assert!(open(&mut fresh, &desk.project()).unwrap_err().contains(key));
    assert_eq!(fs::read(desk.project()).unwrap(), bytes);
}

#[test]
fn picked_measurement_points_survive_saving_and_can_be_continued() {
    for mode in [MeasureMode::Distance, MeasureMode::Area] {
        let desk = Desk::new();
        let mut first = desk.user("first");
        load(&mut first, &desk.at("scans/hall.xyz"));
        first.measure.mode = Some(mode);
        first.measure.push([1.0, 0.0, 0.0]).unwrap();
        if mode == MeasureMode::Area {
            first.measure.push([0.0, 1.0, 0.0]).unwrap();
        }
        let picked = first.measure.current.clone();
        save(&mut first, &desk.project()).unwrap();
        let bytes = desk.text();

        let mut second = desk.user("second");
        open(&mut second, &desk.project()).unwrap();
        assert_eq!(second.measure.current, picked);
        assert_eq!(second.measure.mode, Some(mode));
        assert_eq!(save(&mut second, &desk.project()), Ok(false));
        assert_eq!(desk.text(), bytes);
        second.measure.push([0.0, 0.0, 1.0]).unwrap();
        assert!(second.measure.current.as_ref().unwrap().complete());

        let mut fresh = desk.user("third");
        load(&mut fresh, &desk.at("roof.xyz"));
        fresh.measure.mode = Some(mode);
        fresh.measure.push([7.0; 3]).unwrap();
        assert!(open(&mut fresh, &desk.project())
            .unwrap_err()
            .contains("measurement"));
        assert_eq!(fresh.measure.current.unwrap().points, vec![[7.0; 3]]);
    }
}

#[test]
fn scan_edits_prevent_saving_and_opening_over_the_workspace() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    fill(&mut studio, &desk);
    save(&mut studio, &desk.project()).unwrap();
    let original = fs::read(desk.project()).unwrap();
    let copy = desk.at("copy.ifcx");

    let mut fresh = desk.user("second");
    load(&mut fresh, &studio.clouds[0].cloud.path);
    let mut colours = pointcloud_core::photo_colour::PointColours::new(4);
    colours.set(0, [10, 20, 30]);
    fresh.clouds[0].colours = Some(Arc::new(colours));
    assert!(open(&mut fresh, &desk.project())
        .unwrap_err()
        .contains("colours from photos"));
    assert!(fresh.clouds[0].colours.is_some());

    // Faces without a project stay in the way of opening one.
    let mut other = desk.user("third");
    load(&mut other, &studio.clouds[0].cloud.path);
    other.clouds[0].faces = Some(crate::faces::FaceLayer::showing(Arc::default(), true));
    assert!(open(&mut other, &desk.project())
        .unwrap_err()
        .contains("faces were detected in hall.xyz"));
    assert!(other.clouds[0].faces.is_some());
    assert_eq!(fs::read(desk.project()).unwrap(), original);
    assert!(!copy.exists());

    studio.clouds[0].mesh = Some(Arc::default());
    studio.clouds[0].mesh_from_file = true;
    assert!(studio.project_document().is_ok());
}

#[test]
fn detected_faces_are_kept_beside_the_project_and_come_back() {
    let desk = Desk::new();
    let room = crate::faces::tests::write_room_xyz(desk.folder.path());
    let mut first = desk.user("first");
    crate::faces::tests::open_layer(&mut first, &room);
    crate::faces::tests::detect(&mut first, serde_json::json!({}));
    load(&mut first, &desk.at("roof.xyz"));
    let with_faces = |studio: &Studio| {
        studio
            .clouds
            .iter()
            .position(|entry| entry.faces.is_some())
            .expect("a scan with faces")
    };
    let found = first.faces_to_keep(with_faces(&first)).unwrap();
    assert!(found.surfaces.planes.len() >= 6);
    assert_eq!((found.scans.len(), &found.outdated), (1, &None));
    let drawn = |studio: &Studio| {
        let layer = studio.clouds[with_faces(studio)].faces.as_ref().unwrap();
        layer.shown().map(|mesh| mesh.triangles.len())
    };
    assert!(drawn(&first).unwrap() > 0);

    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let named = |studio: &Studio| {
        let open = studio.project.open.as_ref().unwrap();
        open.document
            .scans
            .iter()
            .find_map(|scan| scan.faces.clone())
    };
    let kept = named(&first).unwrap();
    let count = found.surfaces.planes.len() + found.surfaces.cylinders.len();
    assert_eq!((kept.count, kept.visible), (count as u64, true));
    assert!(kept.file.ends_with(".faces"));
    let file = desk.at(&kept.file);
    let good = fs::read(&file).unwrap();
    assert!(desk.text().contains(&format!("\"{}\"", kept.file)));

    // Another user gets the same faces, drawn the same.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    let back = second.faces_to_keep(with_faces(&second)).unwrap();
    assert_eq!(back.surfaces, found.surfaces);
    assert_eq!(
        (back.scans.len(), &back.outdated, back.visible),
        (1, &None, true)
    );
    assert_eq!(back.seconds.to_bits(), found.seconds.to_bits());
    assert_eq!(drawn(&second), drawn(&first));
    // They are the faces of the file, so a save writes nothing.
    assert_eq!(
        second
            .project_document()
            .unwrap()
            .0
            .scans
            .iter()
            .find_map(|scan| scan.faces.clone()),
        Some(kept.clone())
    );
    assert_eq!(save(&mut second, &desk.project()), Ok(false));

    // Hidden faces come back hidden, in the same file.
    let at = with_faces(&second);
    let _ = second.update(Message::Faces(crate::faces::FaceAction::Visible(at, false)));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!named(&second).unwrap().visible);
    assert_eq!(fs::read(&file).unwrap(), good);
    let mut third = desk.user("third");
    open(&mut third, &desk.project()).unwrap();
    assert_eq!(drawn(&third), None);
    assert!(!third.faces_to_keep(with_faces(&third)).unwrap().visible);

    // Faces that are damaged or gone: the project does not open.
    let mut other = good.clone();
    let last = other.len() - 3;
    other[last] ^= 1;
    for bad in [Some(other), Some(good[..30].to_vec()), None] {
        match bad {
            Some(bytes) => fs::write(&file, bytes).unwrap(),
            None => fs::remove_file(&file).unwrap(),
        }
        let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
        assert!(error.contains("the detected faces of room.xyz"), "{error}");
    }
    // Saving puts them back.
    let _ = third.update(Message::Faces(crate::faces::FaceAction::Visible(
        with_faces(&third),
        true,
    )));
    assert_eq!(save(&mut third, &desk.project()), Ok(true));
    assert_eq!(fs::read(&file).unwrap(), good);

    // Faces that are out of date say so after the project is opened again,
    // in a file of their own; the old one goes.
    let at = with_faces(&third);
    let total = third.clouds[at].cloud.total_points;
    third.clouds[at].deleted = Some(deleted(total, &[5]));
    third.settle_faces();
    let outdated = third.faces_to_keep(at).unwrap().outdated;
    assert_eq!(outdated, Some(("points".to_owned(), "room.xyz".to_owned())));
    assert_eq!(save(&mut third, &desk.project()), Ok(true));
    assert!(!file.exists());
    let mut fourth = desk.user("fourth");
    open(&mut fourth, &desk.project()).unwrap();
    let at = with_faces(&fourth);
    assert_eq!(fourth.faces_to_keep(at).unwrap().outdated, outdated);
    assert_eq!(fourth.faces_to_keep(at).unwrap().surfaces, found.surfaces);

    // With the faces cleared the project names none and no file is left.
    fourth.clouds[at].faces = None;
    assert_eq!(save(&mut fourth, &desk.project()), Ok(true));
    assert!(!desk.text().contains(".faces\""));
    let left: Vec<_> = fs::read_dir(desk.folder.path())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.ends_with(".faces"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

fn painted(
    total: u64,
    points: &[(u64, [u8; 3])],
) -> Arc<pointcloud_core::photo_colour::PointColours> {
    let mut colours = pointcloud_core::photo_colour::PointColours::new(total);
    for (ordinal, rgb) in points {
        colours.set(*ordinal, *rgb);
    }
    Arc::new(colours)
}

#[test]
fn photo_colours_are_kept_beside_the_project_and_come_back() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    first.clouds[0].colours = Some(painted(4, &[(1, [10, 20, 30]), (3, [40, 50, 60])]));
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let key = "openaec::pointcloud::scan";
    let file: Value = serde_json::from_str(&desk.text()).unwrap();
    let scan = file["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["attributes"][key]["colouredPoints"] == 2)
        .expect("the scan names its photo colours");
    let name = scan["attributes"][key]["coloursPath"].as_str().unwrap();
    let colours = desk.at(name);
    assert!(colours.is_file(), "{name}");
    let before = desk.text();
    assert_eq!(save(&mut first, &desk.project()), Ok(false));
    assert_eq!(desk.text(), before);

    // On another computer the same points have the same colours.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    let back = second.clouds[0].colours.clone().expect("colours");
    assert_eq!(
        (0..4).map(|point| back.get(point)).collect::<Vec<_>>(),
        [None, Some([10, 20, 30]), None, Some([40, 50, 60])]
    );
    assert!(second.clouds[1].colours.is_none());
    assert_eq!(save(&mut second, &desk.project()), Ok(false));

    // A workspace without a project does not lose its colours to one.
    let mut third = desk.user("third");
    load(&mut third, &desk.at("scans/hall.xyz"));
    third.clouds[0].colours = Some(painted(4, &[(0, [1, 1, 1])]));
    assert!(open(&mut third, &desk.project())
        .unwrap_err()
        .contains("hall.xyz has colours from photos"));
    assert!(third.clouds[0].colours.is_some());

    // Colours that are damaged or gone: the project does not open.
    let good = fs::read(&colours).unwrap();
    let mut other = good.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    for bad in [Some(other), Some(good[..30].to_vec()), None] {
        match bad {
            Some(bytes) => fs::write(&colours, bytes).unwrap(),
            None => fs::remove_file(&colours).unwrap(),
        }
        let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
        assert!(
            error.contains("the photo colours of scans/hall.xyz"),
            "{error}"
        );
    }
    // Saving puts them back.
    first.clouds[1].visible = !first.clouds[1].visible;
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    assert_eq!(fs::read(&colours).unwrap(), good);

    // Other colours: a new file, and the old one goes.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    second.clouds[0].colours = Some(painted(4, &[(2, [7, 7, 7])]));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!colours.exists());
    // With the colours taken away the project names none.
    second.clouds[0].colours = None;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!desk.text().contains(".colours\""));
    let left: Vec<_> = fs::read_dir(desk.folder.path())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.ends_with(".colours"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // Colours for another number of points close the project again.
    second.clouds[0].colours = Some(painted(4, &[(1, [10, 20, 30])]));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    let mut fifth = desk.user("fifth");
    load(&mut fifth, &desk.at("scans/hall.xyz"));
    load(&mut fifth, &desk.at("roof.xyz"));
    let mut loaded = file::open(&desk.project(), Checksums::new()).unwrap();
    let id = loaded.open.document.scans[0].id.clone();
    loaded.colours.insert(id, painted(5, &[(4, [1, 2, 3])]));
    let _ = fifth.update(Message::Project(ProjectAction::Opened(
        Ok(Box::new(loaded)),
        None,
    )));
    let _ = fifth.settle_project();
    assert!(fifth.project.open.is_none());
    assert!(
        fifth.status.contains("another number of points"),
        "{}",
        fifth.status
    );
    assert!(fifth.clouds[0].colours.is_none());
}

fn roof_mesh() -> Arc<pointcloud_core::MeshGeometry> {
    Arc::new(pointcloud_core::MeshGeometry {
        vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.25], [0.0, 1.0, 1.0 / 3.0]],
        triangles: vec![[0, 1, 2]],
        colors: Some(vec![[9, 8, 7]; 3]),
        normals: None,
    })
}

#[test]
fn a_generated_mesh_is_kept_beside_the_project_and_comes_back() {
    let desk = Desk::new();
    let mut first = desk.user("first");
    fill(&mut first, &desk);
    first.clouds[0].mesh = Some(roof_mesh());
    first.clouds[0].mesh_visible = false;
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let key = "openaec::pointcloud::scan";
    let file: Value = serde_json::from_str(&desk.text()).unwrap();
    let scan = file["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["attributes"][key]["meshTriangles"] == 1)
        .expect("the scan names its mesh");
    assert_eq!(scan["attributes"][key]["meshHidden"], true);
    let name = scan["attributes"][key]["meshPath"].as_str().unwrap();
    let mesh = desk.at(name);
    assert!(mesh.is_file(), "{name}");
    let before = desk.text();
    assert_eq!(save(&mut first, &desk.project()), Ok(false));
    assert_eq!(desk.text(), before);

    // On another computer the same mesh is on the same scan.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    let back = second.clouds[0].mesh.clone().expect("a mesh");
    let made = roof_mesh();
    assert_eq!(back.vertices, made.vertices);
    assert_eq!(back.triangles, made.triangles);
    assert_eq!(back.colors, made.colors);
    assert!(back.normals.is_none());
    assert!(!second.clouds[0].mesh_from_file);
    assert!(!second.clouds[0].mesh_visible);
    assert!(second.clouds[0].mesh_topology.is_some());
    assert!(second.clouds[1].mesh.is_none());
    assert_eq!(save(&mut second, &desk.project()), Ok(false));

    // A texture from photos on that mesh is kept as well.
    let textures = |desk: &Desk| -> Vec<String> {
        fs::read_dir(desk.folder.path())
            .unwrap()
            .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
            .filter(|name| name.ends_with(".texture"))
            .collect()
    };
    let made = Arc::new(texture_file::tests::sample(Arc::clone(&back)));
    second.clouds[0].texture = Some(Arc::clone(&made));
    second.clouds[0].texture_visible = true;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    let kept = textures(&desk);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let texture = desk.at(&kept[0]);
    let good = fs::read(&texture).unwrap();
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    let mut painter = desk.user("painter");
    open(&mut painter, &desk.project()).unwrap();
    let shown = painter.clouds[0].texture.clone().expect("a texture");
    assert!(texture_file::tests::same(&shown, &made));
    assert!(Arc::ptr_eq(
        &shown.mesh,
        painter.clouds[0].mesh.as_ref().unwrap()
    ));
    assert!(painter.clouds[0].texture_visible);
    assert_eq!(save(&mut painter, &desk.project()), Ok(false));
    // Hidden, it comes back hidden, in the same file.
    painter.clouds[0].texture_visible = false;
    assert_eq!(save(&mut painter, &desk.project()), Ok(true));
    assert_eq!(textures(&desk), kept);
    let mut viewer = desk.user("viewer");
    open(&mut viewer, &desk.project()).unwrap();
    assert!(viewer.clouds[0].texture.is_some() && !viewer.clouds[0].texture_visible);
    // A texture that is damaged or gone: the project does not open.
    let mut other = good.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    for bad in [Some(other), Some(good[..60].to_vec()), None] {
        match bad {
            Some(bytes) => fs::write(&texture, bytes).unwrap(),
            None => fs::remove_file(&texture).unwrap(),
        }
        let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
        assert!(
            error.contains("the texture of the mesh of scans/hall.xyz"),
            "{error}"
        );
    }
    // Saving puts it back; without the texture its file goes.
    viewer.clouds[0].texture_visible = true;
    assert_eq!(save(&mut viewer, &desk.project()), Ok(true));
    assert_eq!(fs::read(&texture).unwrap(), good);
    viewer.clouds[0].texture = None;
    viewer.clouds[0].texture_visible = false;
    assert_eq!(save(&mut viewer, &desk.project()), Ok(true));
    assert!(textures(&desk).is_empty());

    // A workspace without a project does not lose its mesh to one.
    let mut third = desk.user("third");
    load(&mut third, &desk.at("scans/hall.xyz"));
    third.clouds[0].mesh = Some(roof_mesh());
    assert!(open(&mut third, &desk.project())
        .unwrap_err()
        .contains("a mesh was made of hall.xyz"));
    assert!(third.clouds[0].mesh.is_some());

    // A mesh that is damaged or gone: the project does not open.
    let good = fs::read(&mesh).unwrap();
    let mut other = good.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    for bad in [Some(other), Some(good[..30].to_vec()), None] {
        match bad {
            Some(bytes) => fs::write(&mesh, bytes).unwrap(),
            None => fs::remove_file(&mesh).unwrap(),
        }
        let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
        assert!(error.contains("the mesh of scans/hall.xyz"), "{error}");
    }
    // Saving puts it back.
    first.clouds[1].visible = !first.clouds[1].visible;
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    assert_eq!(fs::read(&mesh).unwrap(), good);

    // Shown again: the same file, and the project says so.
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    second.clouds[0].mesh_visible = true;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!desk.text().contains("meshHidden\": true"));
    assert!(mesh.is_file());
    // Another mesh: a new file, and the old one goes.
    second.clouds[0].mesh = Some(Arc::new(pointcloud_core::MeshGeometry {
        vertices: vec![[0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        triangles: vec![[0, 1, 2]],
        colors: None,
        normals: None,
    }));
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!mesh.exists());
    // Without the mesh the project names none.
    second.clouds[0].mesh = None;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    assert!(!desk.text().contains(".mesh\""));
    let left: Vec<_> = fs::read_dir(desk.folder.path())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.ends_with(".mesh"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_project_with_a_missing_or_changed_scan_does_not_open() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    fill(&mut studio, &desk);
    save(&mut studio, &desk.project()).unwrap();
    fs::write(desk.at("roof.xyz"), "0 0 3\n12 0 3\n12 8 7\n").unwrap();
    fs::remove_file(desk.at("scans/hall.xyz")).unwrap();
    let error = file::open(&desk.project(), Checksums::new()).unwrap_err();
    assert!(
        error.contains("scans/hall.xyz is missing") && error.contains("roof.xyz is not the file"),
        "{error}"
    );
    assert!(file::open(&desk.at("roof.xyz"), Checksums::new()).is_err());
}

#[test]
fn a_copy_takes_the_data_of_others_along() {
    let desk = Desk::new();
    shared(&desk);
    let mut studio = desk.user("first");
    open(&mut studio, &desk.project()).unwrap();
    let copy = desk.at("copy.ifcx");
    save(&mut studio, &copy).unwrap();
    assert!(fs::read_to_string(&copy)
        .unwrap()
        .contains("9007199254740993123"));
    assert_eq!(studio.project.open.as_ref().unwrap().path, copy);
    let mut second = desk.user("second");
    open(&mut second, &copy).unwrap();
}

#[test]
fn a_list_of_scans_from_the_command_line_grows_into_a_project() {
    let desk = Desk::new();
    let scans = [desk.at("scans/hall.xyz"), desk.at("roof.xyz")];
    crate::ifcx_scans::create(&desk.project(), &scans, "2026-12-22T00:00:00Z").unwrap();
    let text = desk.text();
    let mut studio = desk.user("first");
    open(&mut studio, &desk.project()).unwrap();
    assert_eq!(save(&mut studio, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);
    studio.clouds[1].visible = false;
    assert_eq!(save(&mut studio, &desk.project()), Ok(true));
    let listed = crate::project_open::list(&[desk.project()]);
    assert_eq!(listed.files.len(), 2, "{:?}", listed.errors);
}

#[test]
fn a_new_workspace_leaves_the_project() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    fill(&mut studio, &desk);
    save(&mut studio, &desk.project()).unwrap();
    let text = desk.text();
    let bounds = crate::combined_bounds(&studio.clouds).unwrap();
    studio.set_axis_aligned_section(bounds, bounds);
    let _ = studio.file_action(crate::file_view::FileAction::NewWorkspace);
    assert!(studio.project.open.is_none() && studio.clouds.is_empty());
    assert!(studio.section_exact_bounds.is_none());
    assert_eq!(desk.text(), text);
}

#[test]
fn refused_window_saves_keep_the_active_project_job_pending() {
    let desk = Desk::new();
    let mut studio = desk.user("first");
    load(&mut studio, &desk.at("roof.xyz"));
    save(&mut studio, &desk.project()).unwrap();
    let other = desk.at("other.ifcx");

    for open in [false, true] {
        let (reply, task) = if open {
            let (send, receive) = std::sync::mpsc::channel();
            let task = studio.api_open_project(desk.project(), send);
            (receive.recv().unwrap(), task)
        } else {
            studio.api_save_project(None, false)
        };
        let job = reply["job_id"].as_str().unwrap();
        for action in [
            ProjectAction::Save,
            ProjectAction::Chosen(Some(other.clone())),
        ] {
            let _ = studio.update(Message::Project(action));
            assert!(
                studio.project.busy(),
                "a refused save released the active project job"
            );
            assert_eq!(studio.api_jobs[job]["state"], "running");
            assert_eq!(
                studio.api_save_project(Some(other.clone()), false).0["ok"],
                false
            );
        }
        let messages =
            crate::import_api_tests::task_messages(task, |m| matches!(m, Message::Project(_)));
        assert_eq!(messages.len(), 1);
        for message in messages {
            let _ = studio.update(message);
        }
        assert!(!studio.project.busy());
        assert_eq!(studio.api_jobs[job]["state"], "complete");
        assert!(!other.exists());
    }
}

#[test]
fn the_local_api_saves_and_opens_a_project_as_a_job() {
    let send = |studio: &mut Studio, body: Value| {
        let command: ApiCommand = serde_json::from_value(body).unwrap();
        let (reply, receive) = std::sync::mpsc::channel();
        let _ = studio.handle_api(ApiRequest { command, reply });
        receive.recv().unwrap()
    };
    let desk = Desk::new();
    let mut studio = desk.user("first");
    let refused = send(&mut studio, json!({"command": "save_project"}));
    assert_eq!(refused["ok"], false);
    load(&mut studio, &desk.at("roof.xyz"));
    let refused = send(
        &mut studio,
        json!({"command": "save_project", "path": "survey.ifcx"}),
    );
    assert_eq!(refused["ok"], false);
    let answer = send(
        &mut studio,
        json!({"command": "save_project", "path": desk.project()}),
    );
    assert_eq!(answer["ok"], true, "{answer}");
    let status = send(&mut studio, json!({"command": "status"}));
    assert_eq!(status["result"]["project_pending"], true);
    studio.project.pending = false;
    save(&mut studio, &desk.project()).unwrap();
    let status = send(&mut studio, json!({"command": "status"}));
    assert_eq!(status["result"]["project"]["scans"], 1);
    assert_eq!(status["result"]["project_pending"], false);
    let answer = send(
        &mut studio,
        json!({"command": "open", "path": desk.project()}),
    );
    assert_eq!(answer["accepted"], true, "{answer}");
    let job = answer["job_id"].clone();
    let _ = studio.update(Message::Project(ProjectAction::Opened(
        Err("gone".into()),
        job.as_str().map(str::to_owned),
    )));
    let answer = send(&mut studio, json!({"command": "job", "id": job}));
    assert_eq!(answer["job"]["state"], "failed");
}

/// Put the window layout of the project back, as the ticks of the window do.
fn settle_layout(studio: &mut Studio) {
    for _ in 0..20 {
        if !studio.document_persistence.restoring() {
            break;
        }
        let _ = studio.settle_document_restore();
    }
    assert!(
        !studio.document_persistence.restoring(),
        "{}",
        studio.status
    );
}

/// Close a tab as its cross does.
fn close_tab(studio: &mut Studio, tab: &TabId) {
    let close = crate::view_tabs::TabAction::Close(tab.clone());
    let _ = studio.update(Message::Tabs(close));
}

/// The tabs of each part of the window.
fn parts(studio: &Studio) -> Vec<Vec<String>> {
    let layout = studio.window_layout();
    let panes = layout.workspace.panes();
    panes.into_iter().map(|pane| pane.tabs.clone()).collect()
}

#[test]
fn the_window_layout_is_kept_in_the_project_and_comes_back() {
    use crate::document_panes::{layout::Side, Action};
    let desk = Desk::new();
    let mut first = desk.user("first");
    load(&mut first, &desk.at("scans/hall.xyz"));
    // Only the 3D model: there is no layout to keep.
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let workspace = "openaec::pointcloud::workspace";
    assert!(!desk.text().contains(workspace));

    let source = camera_views::source_key(&first.clouds[0].cloud.path);
    let views = ["Entrance", "Roof"].map(|name| {
        let view = SavedView::camera(source.clone(), name, 0.3, 0.2, 2.0, [5.0, -4.0]);
        let tab = TabId::View(view.guid.clone());
        first.views.list.push(view);
        tab
    });
    for tab in &views {
        let show = crate::view_tabs::TabAction::Show(tab.clone());
        let _ = first.update(Message::Tabs(show));
    }
    let _ = first.update(Message::Documents(Action::SplitCurrent(Side::Right)));
    let arranged = parts(&first);
    assert_eq!(arranged.len(), 2, "{arranged:?}");
    assert_eq!(arranged.concat().len(), 3, "{arranged:?}");
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    assert!(desk.text().contains(workspace));
    assert!(!desk.text().contains(desk.folder.path().to_str().unwrap()));
    assert_eq!(save(&mut first, &desk.project()), Ok(false));

    // Another user gets the same tabs in the same parts, and a save without
    // a change changes no byte.
    let text = desk.text();
    let mut second = desk.user("second");
    open(&mut second, &desk.project()).unwrap();
    // A save before the layout is back does not lose it.
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    settle_layout(&mut second);
    assert_eq!(parts(&second), arranged);
    assert_eq!(save(&mut second, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);

    // Both arrange their window, and one changes the project as well: the
    // work of both is saved, with the layout of the first to save.
    close_tab(&mut first, &views[0]);
    assert_eq!(save(&mut first, &desk.project()), Ok(true));
    let kept = parts(&first);
    close_tab(&mut second, &views[1]);
    second.clouds[0].visible = false;
    assert_eq!(save(&mut second, &desk.project()), Ok(true));
    let mut third = desk.user("third");
    open(&mut third, &desk.project()).unwrap();
    settle_layout(&mut third);
    assert!(!third.clouds[0].visible);
    assert_eq!(parts(&third), kept);

    // How the window is arranged does not keep another project from being
    // opened.
    close_tab(&mut third, &views[1]);
    assert_eq!(third.unsaved_project_work(), None);
    // With only the model open the project keeps no layout.
    assert_eq!(save(&mut third, &desk.project()), Ok(true));
    assert!(!file::open(&desk.project(), Checksums::new())
        .unwrap()
        .open
        .document
        .workspace
        .is_some());
}

#[test]
fn a_file_of_another_program_opens_empty_and_keeps_what_it_has() {
    let desk = Desk::new();
    let text = include_str!("shared.ifcx");
    fs::write(desk.project(), text).unwrap();
    let mut studio = desk.user("first");
    open(&mut studio, &desk.project()).unwrap();
    assert!(studio.clouds.is_empty());
    assert_eq!(save(&mut studio, &desk.project()), Ok(false));
    assert_eq!(desk.text(), text);
    load(&mut studio, &desk.at("roof.xyz"));
    assert_eq!(save(&mut studio, &desk.project()), Ok(true));
    let saved = desk.text();
    for kept in ["9007199254740993123", "of a newer version", "roof.xyz"] {
        assert!(saved.contains(kept), "{kept} is gone");
    }
    // A project of the wizard is opened there.
    let wizard = r#"{"header":{"ifcxVersion":"ifcx_alpha"},"imports":[],"schemas":{},"data":[{"path":"a","attributes":{"openaec::pointcloud::survey":{}}}]}"#;
    fs::write(desk.at("wizard.ifcx"), wizard).unwrap();
    let error = file::open(&desk.at("wizard.ifcx"), Checksums::new()).unwrap_err();
    assert!(error.contains("Pointcloud to Drawing"), "{error}");
}
