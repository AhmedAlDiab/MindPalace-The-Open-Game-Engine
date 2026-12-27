//! Case-collision, walk-depth, and crash-recovery tests for `mp build web`.

use std::fs;

use super::helpers::{TempDir, assert_failure, base_project, replace_in_file, run, write_file};

#[test]
fn case_collisions_and_uppercase_reserved_names_are_paths_errors() {
    let temp = TempDir::new();

    let collision = temp.join("case-collision");
    base_project(&collision);
    let upper = collision.join("assets/Logo.png");
    let lower = collision.join("assets/logo.png");
    write_file(&upper, "upper");
    write_file(&lower, "lower");
    let entries: Vec<_> = fs::read_dir(collision.join("assets"))
        .expect("read assets")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    if entries.iter().any(|n| n == "Logo.png") && entries.iter().any(|n| n == "logo.png") {
        let output = run(&["build", "web", collision.to_str().unwrap(), "--json"]);
        let value = assert_failure(&output, 1, "build web", "paths");
        let error = value["error"].as_str().expect("error string");
        assert!(error.contains("collision"), "{value}");
    }

    let reserved = temp.join("upper-reserved");
    base_project(&reserved);
    replace_in_file(
        &reserved.join("mindpalace.toml"),
        "main_scene = \"scenes/main.scene.json\"",
        "main_scene = \"INDEX.HTML\"",
    );
    let output = run(&["build", "web", reserved.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "paths");
    let error = value["error"].as_str().expect("error string");
    assert!(
        error.contains("reserved") || error.contains("collides"),
        "{value}"
    );
}

#[test]
fn walk_depth_cap_rejects_deep_assets_and_scripts() {
    let temp = TempDir::new();

    let deep_assets = temp.join("deep-assets");
    base_project(&deep_assets);
    let mut cursor = deep_assets.join("assets");
    for _ in 0..65 {
        cursor = cursor.join("d");
    }
    fs::create_dir_all(&cursor).expect("create deep assets dir");
    let output = run(&["build", "web", deep_assets.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 2, "build web", "assets");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("depth") && error.contains("64"), "{value}");

    let deep_scripts = temp.join("deep-scripts");
    base_project(&deep_scripts);
    let mut cursor = deep_scripts.join("scripts");
    for _ in 0..65 {
        cursor = cursor.join("s");
    }
    fs::create_dir_all(&cursor).expect("create deep scripts dir");
    let output = run(&["build", "web", deep_scripts.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "project");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("depth") && error.contains("64"), "{value}");
}

#[cfg(unix)]
#[test]
fn backup_recovery_restores_missing_target_before_stage_creation() {
    use super::fake_tools::{FAKE_BINDGEN_FAIL, FAKE_CARGO_OK, path_with, run_mp, write_script};

    let temp = TempDir::new();
    let project = temp.join("recover");
    base_project(&project);
    write_file(&project.join("dist/.mp-web-backup-1-0/marker.txt"), "old");
    write_file(
        &project.join("dist/.mp-web-backup-2-0/marker.txt"),
        "newest",
    );
    assert!(!project.join("dist/web").exists());

    let bin = temp.join("bin");
    write_script(&bin, "cargo", FAKE_CARGO_OK);
    write_script(&bin, "wasm-bindgen", FAKE_BINDGEN_FAIL);
    let envs = vec![("PATH", path_with(&bin))];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_failure(&output, 4, "build web", "bindgen");
    let restored = fs::read_to_string(project.join("dist/web/marker.txt"))
        .expect("backup must be restored before stage creation");
    assert_eq!(restored, "newest");
}
