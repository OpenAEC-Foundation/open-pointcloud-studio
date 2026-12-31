//! The commands in a session without a window, as `pointcloud-cli` runs them.

use std::fs;

use serde_json::{json, Value};

use super::*;

fn scans() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    fs::write(
        folder.path().join("hall.xyz"),
        "0 0 0\n12 0 0\n12 8 0\n0 8 3\n",
    )
    .unwrap();
    fs::write(folder.path().join("roof.xyz"), "0 0 3\n12 0 3\n12 8 6\n").unwrap();
    folder
}

fn within(folder: &Path) -> Folders {
    Folders::new(vec![folder.into()], vec![folder.into()])
}

fn run(host: &mut dyn Host, id: &str, params: Value) -> Value {
    host.execute(id, &params)
        .unwrap_or_else(|error| panic!("{id}: {error}"))
}

fn count(host: &mut dyn Host) -> usize {
    run(host, "document.inspect", json!({}))["scans"]
        .as_array()
        .map_or(0, Vec::len)
}

#[test]
fn refine_without_a_window_preserves_the_two_source_layers() {
    use std::fmt::Write;

    let folder = tempfile::tempdir().unwrap();
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let mut session = headless(within(folder.path()), None).unwrap();
    let host = session.as_mut();
    let offset = [0.035, -0.025, 0.045];
    for (name, [dx, dy, dz]) in [("fixed.xyz", [0.0; 3]), ("moving.xyz", offset)] {
        let path = folder.path().join(name);
        let mut points = String::new();
        for i in 0..21 {
            for j in 0..21 {
                let (a, b) = (f64::from(i) / 10.0, f64::from(j) / 10.0);
                for [x, y, z] in [[a, b, 0.0], [a, 0.0, b], [0.0, a, b]] {
                    writeln!(points, "{} {} {}", x + dx, y + dy, z + dz).unwrap();
                }
            }
        }
        fs::write(&path, points).unwrap();
        run(host, "scan.open", json!({"path": path}));
    }
    run(host, "registration.setup", json!({"fixed": 0, "moving": 1}));
    let refined = run(host, "registration.refine", json!({}));
    let result = &refined["job"]["result"];
    assert_eq!(refined["job"]["state"], "complete");
    assert!(result["matched"].as_u64().unwrap() > 0);
    assert!(result["rms"].as_f64().unwrap() < 0.0001);
    let matrix = run(host, "registration.getMatrix", json!({}));
    assert_eq!(matrix["registration"]["transform"], result["transform"]);
    for (axis, delta) in offset.into_iter().enumerate() {
        let fitted = result["transform"]["translation"][axis].as_f64().unwrap();
        assert!((fitted + delta).abs() < 0.0001);
    }
    let inspected = run(host, "document.inspect", json!({}));
    let scans = inspected["scans"].as_array().unwrap();
    assert_eq!(scans.len(), 2);
    assert!(scans.iter().all(|scan| scan["visible"] == true));
}

#[test]
fn align_and_export_a_scan_from_world_point_pairs_without_a_window() {
    let folder = scans();
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let shifted = folder.path().join("moving.xyz");
    fs::write(&shifted, "0 0 3\n12 0 3\n12 8 3\n0 8 6\n").unwrap();
    let mut session = headless(within(folder.path()), None).unwrap();
    let host = session.as_mut();
    for path in [folder.path().join("hall.xyz"), shifted] {
        run(host, "scan.open", json!({"path": path}));
    }
    run(host, "registration.setup", json!({"fixed": 0, "moving": 1}));
    for [x, y] in [[0, 0], [12, 0], [12, 8]] {
        run(
            host,
            "registration.addPair",
            json!({"fixed": [x, y, 0], "moving": [x, y, 3]}),
        );
    }
    run(host, "registration.fit", json!({}));
    let fit = run(host, "registration.getMatrix", json!({}));
    assert_eq!(fit["registration"]["has_alignment"], true);
    let transform = &fit["registration"]["transform"];
    assert!((transform["translation"][2].as_f64().unwrap() + 3.0).abs() < 1e-8);
    run(
        host,
        "registration.setMatrix",
        json!({"transform": transform}),
    );

    let target = folder.path().join("aligned.e57");
    let sidecar = target.with_extension("registration.json");
    fs::write(&sidecar, "keep").unwrap();
    let params = json!({"path": target});
    assert!(host.execute("registration.export", &params).is_err());
    assert_eq!(fs::read_to_string(&sidecar).unwrap(), "keep");
    assert!(!target.exists());
    fs::remove_file(&sidecar).unwrap();

    run(host, "registration.export", params);
    let registered = pointcloud_core::open(&target, 10).unwrap();
    let fixed = pointcloud_core::open(folder.path().join("hall.xyz"), 10).unwrap();
    assert_eq!(registered.points.len(), 4);
    for (point, reference) in registered.points.iter().zip(&fixed.points) {
        for (actual, expected) in point.xyz.iter().zip(reference.xyz) {
            assert!((actual - expected).abs() < 1e-5);
        }
    }
    let saved: Value = serde_json::from_slice(&fs::read(sidecar).unwrap()).unwrap();
    assert!((saved["translation"][2].as_f64().unwrap() + 3.0).abs() < 1e-8);
}

#[test]
fn a_project_is_made_changed_and_saved_without_a_window() {
    let folder = scans();
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let at = |name: &str| folder.path().join(name);
    let mut host = headless(within(folder.path()), None).unwrap();
    let host = host.as_mut();
    let empty = run(host, "document.inspect", json!({}));
    assert_eq!(
        (&empty["path"], &empty["unsaved"]),
        (&Value::Null, &json!(false))
    );
    assert!(host.kept().is_empty());

    run(host, "scan.open", json!({"path": at("hall.xyz")}));
    run(host, "scan.open", json!({"path": at("roof.xyz")}));
    assert_eq!(count(host), 2);
    assert!(host.front().unsaved);
    let project = at("survey.ifcx");
    run(host, "file.save", json!({"path": project}));
    let front = host.front();
    assert!(front.path.is_some() && !front.unsaved);
    let saved = fs::read(&project).unwrap();
    run(host, "file.save", json!({}));
    assert_eq!(fs::read(&project).unwrap(), saved);

    // A change, taken back and done again.
    run(
        host,
        "scan.setVisible",
        json!({"index": 1, "visible": false}),
    );
    let hidden = |host: &mut dyn Host| {
        run(host, "document.inspect", json!({}))["scans"][1]["visible"] == json!(false)
    };
    assert!(hidden(host) && host.front().unsaved);
    run(host, "edit.undo", json!({}));
    assert!(!hidden(host) && !host.front().unsaved);
    run(host, "edit.redo", json!({}));
    assert!(hidden(host));
    run(host, "edit.undo", json!({}));
    // A scan that was taken out comes back.
    run(host, "scan.remove", json!({"index": 1}));
    assert_eq!(count(host), 1);
    run(host, "edit.undo", json!({}));
    assert_eq!(count(host), 2);
    assert!(!host.front().unsaved);

    // Unsaved work goes on in another session.
    run(host, "file.open", json!({"path": project}));
    run(
        host,
        "scan.setVisible",
        json!({"index": 1, "visible": false}),
    );
    let kept = host.kept();
    assert_eq!(kept.len(), 1);
    let mut other = headless(within(folder.path()), None).unwrap();
    other
        .execute(openaec_command::link::CONTINUE, &kept[0])
        .unwrap();
    assert!(hidden(other.as_mut()) && other.front().unsaved);
    run(other.as_mut(), "file.save", json!({}));
    assert!(!other.front().unsaved);
    let mut third = headless(within(folder.path()), Some(project.to_str().unwrap())).unwrap();
    assert!(hidden(third.as_mut()) && third.front().chosen);

    // What was made again has another identifier, and what followed is still
    // about it; what was taken back stays so.
    run(host, "file.open", json!({"path": project, "discard": true}));
    run(host, "scan.translate", json!({"offset": [5.0, 0.0, 0.0]}));
    run(host, "scan.setActive", json!({"index": 1}));
    run(host, "edit.undo", json!({}));
    let camera = json!({"name": "Hall"});
    let view = run(host, "view.save", camera);
    let guid = view["view"]["guid"].clone();
    let kept = host.kept();
    let mut other = headless(within(folder.path()), None).unwrap();
    other
        .execute(openaec_command::link::CONTINUE, &kept[0])
        .unwrap();
    let seen = run(other.as_mut(), "document.inspect", json!({}));
    assert_eq!(
        seen["scans"],
        run(host, "document.inspect", json!({}))["scans"],
        "{guid}"
    );
    // Work that cannot be told again is not taken for handed over.
    let refused = other.execute(openaec_command::link::CONTINUE, &Value::Null);
    assert!(refused.is_err());

    // Another project does not go over unsaved work.
    let refused = host.execute("file.new", &json!({})).unwrap_err();
    assert!(refused.contains("discard"), "{refused}");
    run(host, "file.new", json!({"discard": true}));
    assert_eq!(count(host), 0);
}

#[test]
fn a_session_stays_inside_its_folders_and_off_the_screen() {
    let (folder, other) = (scans(), scans());
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let mut host = headless(within(folder.path()), None).unwrap();
    let outside = other.path().join("hall.xyz");
    for (id, params) in [
        ("scan.open", json!({"path": outside})),
        ("file.save", json!({"path": other.path().join("a.ifcx")})),
    ] {
        let error = host.execute(id, &params).unwrap_err();
        assert!(error.to_lowercase().contains("folder"), "{error}");
    }
    let error = host.execute("camera.zoomAll", &json!({})).unwrap_err();
    assert!(error.contains("needs the open app"), "{error}");

    run(
        host.as_mut(),
        "scan.open",
        json!({"path": folder.path().join("hall.xyz")}),
    );
    let project = folder.path().join("other.ifcx");
    let error = host
        .execute("scan.open", &json!({"path": project}))
        .unwrap_err();
    assert!(error.contains("file.open"), "{error}");
    // Never over a scan that is open, and a mesh only over a file with a yes.
    let open = folder.path().join("hall.xyz");
    let over = json!({"path": open, "overwrite": true});
    assert!(host.execute("scan.export", &over).is_err());
    let theirs = folder.path().join("theirs.obj");
    fs::write(&theirs, "theirs").unwrap();
    let mesh = json!({"path": theirs, "mode": "terrain"});
    let error = host.execute("mesh.make", &mesh).unwrap_err();
    assert!(error.contains("exists already"), "{error}");
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
    let copy = folder.path().join("copy.xyz");
    run(host.as_mut(), "scan.export", json!({"path": copy}));
    assert!(fs::read_to_string(&copy).unwrap().lines().count() >= 4);
    // A file that is there stays, unless the caller says otherwise.
    assert!(host.execute("scan.export", &json!({"path": copy})).is_err());
    run(
        host.as_mut(),
        "scan.export",
        json!({"path": copy, "overwrite": true}),
    );
    let plan = run(host.as_mut(), "document.preview", json!({}));
    assert!(plan["svg"].as_str().unwrap().contains("<circle"));
    // A project that is none is refused, and what was open stays.
    let broken = folder.path().join("broken.ifcx");
    fs::write(&broken, "{").unwrap();
    assert!(host
        .execute("file.open", &json!({"path": broken, "discard": true}))
        .is_err());
    assert_eq!(count(host.as_mut()), 1);

    // The file of a project stays with it as well, and a project is opened
    // over any kind of unsaved work once the caller says so.
    let project = folder.path().join("survey.ifcx");
    run(host.as_mut(), "file.save", json!({"path": project}));
    let length = json!({"mode": "distance", "points": [[0, 0, 0], [4.2, 0, 0]]});
    run(host.as_mut(), "measure.set", length);
    assert!(host
        .execute("file.open", &json!({"path": broken, "discard": true}))
        .is_err());
    assert!(host.front().path.is_some() && host.front().unsaved);
    run(
        host.as_mut(),
        "file.open",
        json!({"path": project, "discard": true}),
    );
    let seen = run(host.as_mut(), "document.inspect", json!({}));
    assert_eq!(
        (&seen["unsaved"], &seen["measurement"]),
        (&json!(false), &Value::Null)
    );
}
