use super::*;

#[test]
fn invalid_scene_opt_in_writes_parseable_candidate_and_reports_errors() {
    let dir = fixture_dir("allow-invalid");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "scene",
        "set",
        scene.to_str().unwrap(),
        "@scene canvas.width",
        "0",
        "--allow-invalid",
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert_eq!(value["valid"], false);
    assert!(!value["validation_errors"].as_array().unwrap().is_empty());
    let candidate: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&scene).unwrap()).unwrap();
    assert_eq!(candidate["canvas"]["width"], 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_path_requires_a_project_mode_and_repair_conflicts_with_record() {
    for args in [
        vec!["doctor", ".", "--json"],
        vec![
            "doctor",
            ".",
            "--repair-shell",
            "--record-engine-path",
            ".",
            "--json",
        ],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(stdout_json(&output)["ok"], false);
    }
}
