use std::fmt::Write;

use super::*;

#[test]
fn configure_meshing_before_exporting_a_surface_without_a_window() {
    let folder = tempfile::tempdir().unwrap();
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let mut session = headless(within(folder.path()), None).unwrap();
    let host = session.as_mut();
    let source = folder.path().join("plane.xyz");
    let output = folder.path().join("surface.obj");
    let mut grid = String::new();
    for y in 0..10 {
        for x in 0..10 {
            writeln!(grid, "{x} {y} 0").unwrap();
        }
    }
    fs::write(&source, grid).unwrap();
    run(host, "scan.open", json!({"path": source}));
    let limited = run(host, "mesh.setSurfaceSettings", json!({"max_vertices": 25}));
    assert_eq!(limited["surface_settings"]["max_vertices"], 25);

    // Updating the closed-mesh method keeps the configuration of the surface method.
    let closed = run(host, "mesh.setClosedSettings", json!({"voxel": 0.05}));
    assert_eq!(closed["settings"]["voxel"], 0.05);
    let changed = run(host, "mesh.setClosedSettings", json!({"max_hole": 0.1}));
    assert_eq!(changed["settings"]["voxel"], 0.05);
    assert_eq!(changed["settings"]["max_hole"], 0.1);

    let result = run(
        host,
        "mesh.make",
        json!({"mode": "surface", "path": output}),
    );
    assert_eq!(result["job"]["source_points"], 100);
    assert_eq!(result["job"]["vertices"], 25);
    let mesh = fs::read_to_string(output).unwrap();
    assert_eq!(
        mesh.lines().filter(|line| line.starts_with("v ")).count(),
        25
    );
    assert!(mesh.lines().any(|line| line.starts_with("f ")));
}

#[test]
fn detect_faces_with_the_session_settings_without_a_window() {
    let folder = tempfile::tempdir().unwrap();
    crate::camera_views::use_test_directory(&folder.path().join("settings"));
    let mut session = headless(within(folder.path()), None).unwrap();
    let host = session.as_mut();
    let source = folder.path().join("floor.xyz");
    let mut grid = String::new();
    for y in 0..=60 {
        for x in 0..=60 {
            writeln!(grid, "{} {} 0", f64::from(x) / 40.0, f64::from(y) / 40.0).unwrap();
        }
    }
    fs::write(&source, grid).unwrap();
    run(host, "scan.open", json!({"path": source}));
    run(
        host,
        "face.setSettings",
        json!({"min_area": 0.5, "cylinders": false}),
    );
    run(
        host,
        "face.setSettings",
        json!({"distance_tolerance": 0.015}),
    );
    run(host, "face.detect", json!({}));
    let listed = run(host, "face.list", json!({}));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["faces"][0]["class"], "floor");
    assert_eq!(listed["settings"]["min_area"], 0.5);
    assert_eq!(listed["settings"]["distance_tolerance"], 0.015);
    assert_eq!(listed["settings"]["cylinders"], false);
}
