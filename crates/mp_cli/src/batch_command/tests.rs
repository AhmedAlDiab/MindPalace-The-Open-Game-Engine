use super::*;

fn apply_rollback_with(fail: &mut StepFail, writer: impl FnOnce() -> std::io::Result<()>) -> bool {
    if let Err(err) = writer() {
        fail.error = format!("{}; rollback failed: {err}", fail.error);
        fail.exit_code = EXIT_ASSET;
        return true;
    }
    false
}

#[test]
fn rollback_failure_is_reported_and_upgrades_exit_code() {
    let mut fail = StepFail::new("queries", EXIT_VALIDATION, "query failed", "fix");
    let failed = apply_rollback_with(&mut fail, || {
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "read-only fs",
        ))
    });
    assert!(failed);
    assert_eq!(fail.exit_code, EXIT_ASSET);
    assert!(fail.error.contains("query failed"));
    assert!(fail.error.contains("rollback failed: read-only fs"));
}

#[test]
fn restore_guard_restores_original_bytes_on_drop() {
    let dir = std::env::temp_dir().join(format!("mp-batch-restore-drop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.scene.json");
    let original = b"{\"name\":\"orig\"}\n";
    std::fs::write(&scene_path, original).unwrap();

    {
        let mut guard = SceneRestoreGuard::new(&scene_path, original);
        guard.arm();
        write_atomic(&scene_path, b"{\"name\":\"patched\"}\n").unwrap();
    }

    assert_eq!(std::fs::read(&scene_path).unwrap(), original);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn passing_and_failing_verify_spec_with_patch_restore_original_scene() {
    let dir = std::env::temp_dir().join(format!("mp-batch-restore-spec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.scene.json");
    let original = r#"{
  "version": 1,
  "name": "restore-test",
  "canvas": { "width": 320, "height": 240, "background": [0, 0, 0, 1] },
  "root_entities": []
}
"#;
    std::fs::write(&scene_path, original).unwrap();

    let pass_spec = dir.join("pass.json");
    std::fs::write(
        &pass_spec,
        r#"{
  "scene": "main.scene.json",
  "patch": [{ "op": "replace", "path": "/name", "value": "mutated-pass" }],
  "validate": true
}"#,
    )
    .unwrap();
    let code = run(&pass_spec, false, false, false).unwrap();
    assert_eq!(code, 0);
    let persisted = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        persisted.contains("\"mutated-pass\""),
        "passing batch patch must persist: {persisted}"
    );

    let fail_spec = dir.join("fail.json");
    std::fs::write(
        &fail_spec,
        r#"{
  "scene": "main.scene.json",
  "patch": [{ "op": "replace", "path": "/name", "value": "mutated-fail" }],
  "sim": { "ticks": 1, "expect": "0000000000000000" }
}"#,
    )
    .unwrap();
    let fail_code = run(&fail_spec, false, false, false).unwrap();
    assert_eq!(fail_code, EXIT_DIVERGENCE);
    assert_eq!(std::fs::read_to_string(&scene_path).unwrap(), persisted);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_snap_reports_skipped_and_validates_assets() {
    let dir = std::env::temp_dir().join(format!("mp-batch-dry-snap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.scene.json");
    let valid = r#"{
  "version": 1,
  "name": "dry-snap",
  "canvas": { "width": 320, "height": 240, "background": [0, 0, 0, 1] },
  "root_entities": []
}
"#;
    std::fs::write(&scene_path, valid).unwrap();
    let spec_path = dir.join("spec.json");
    std::fs::write(
        &spec_path,
        r#"{ "scene": "main.scene.json", "validate": true, "snap": { "out": "never.png", "width": 160, "height": 120 } }"#,
    )
    .unwrap();
    let spec: BatchSpec =
        serde_json::from_str(&std::fs::read_to_string(&spec_path).unwrap()).unwrap();
    let mut guard = SceneRestoreGuard::new(&scene_path, valid.as_bytes());
    let (_, count, names, skipped) = execute(
        &spec,
        &scene_path,
        Some(&dir.join("never.png")),
        valid.as_bytes(),
        true,
        true,
        &mut guard,
    )
    .expect("dry-run with valid scene succeeds");
    assert!(skipped);
    assert_eq!(count, 1);
    assert_eq!(names, vec!["validate"]);
    assert!(!dir.join("never.png").exists());

    // Missing asset must fail closed during dry-run snap.
    let missing_asset = r#"{
  "version": 1,
  "name": "dry-snap-missing",
  "canvas": { "width": 320, "height": 240, "background": [0, 0, 0, 1] },
  "root_entities": [
    {
      "id": 1,
      "name": "bad_text",
      "components": {
        "Transform": { "x": 10.0, "y": 10.0 },
        "TextMsdf": { "font": "missing/font.msdf.json", "text": "Hi" }
      }
    }
  ]
}
"#;
    std::fs::write(&scene_path, missing_asset).unwrap();
    let mut guard = SceneRestoreGuard::new(&scene_path, missing_asset.as_bytes());
    let err = execute(
        &spec,
        &scene_path,
        Some(&dir.join("never.png")),
        missing_asset.as_bytes(),
        true,
        true,
        &mut guard,
    )
    .expect_err("missing asset must fail dry-run snap");
    assert_eq!(err.step, "snap");
    assert_eq!(err.exit_code, EXIT_VALIDATION);
    let _ = std::fs::remove_dir_all(&dir);
}
