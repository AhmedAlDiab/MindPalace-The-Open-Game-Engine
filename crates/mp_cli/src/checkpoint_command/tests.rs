use super::*;

fn scratch_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-cp-atomic-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::write(dir.join("mindpalace.toml"), "[project]\nname = \"cp\"\n").unwrap();
    fs::write(dir.join("scenes/main.scene.json"), r#"{"name":"v1"}"#).unwrap();
    dir
}

#[test]
fn failed_resave_preserves_existing_checkpoint() {
    let dir = scratch_project("resave");
    assert_eq!(run_save("base", &dir, false).unwrap(), 0);
    let old_manifest = fs::read_to_string(dir.join(".mp/checkpoints/base/manifest.json")).unwrap();
    let old_scene =
        fs::read_to_string(dir.join(".mp/checkpoints/base/files/scenes/main.scene.json")).unwrap();

    // Mutate scene and block tmp dir creation by placing a regular file at `base.tmp`.
    fs::write(dir.join("scenes/main.scene.json"), r#"{"name":"v2"}"#).unwrap();
    let blocker = dir.join(".mp/checkpoints/base.tmp");
    fs::write(&blocker, "not a dir").unwrap();

    let err = run_save("base", &dir, false);
    assert!(
        err.is_err(),
        "re-save must fail when staging dir is blocked"
    );
    assert_eq!(
        fs::read_to_string(dir.join(".mp/checkpoints/base/manifest.json")).unwrap(),
        old_manifest
    );
    assert_eq!(
        fs::read_to_string(dir.join(".mp/checkpoints/base/files/scenes/main.scene.json")).unwrap(),
        old_scene
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupted_checkpoint_fails_restore_without_modifying_project() {
    let dir = scratch_project("corrupt");
    assert_eq!(run_save("base", &dir, false).unwrap(), 0);

    // Mutate project file to confirm restore does not overwrite it on failure.
    let live_scene = dir.join("scenes/main.scene.json");
    let live_content = r#"{"name":"live-unsaved"}"#;
    fs::write(&live_scene, live_content).unwrap();

    // Also add an extra untracked file to confirm restore does not delete it on failure.
    let extra = dir.join("scenes/extra.scene.json");
    fs::write(&extra, r#"{"name":"extra"}"#).unwrap();

    // Corrupt the stored checkpoint file.
    let stored = dir.join(".mp/checkpoints/base/files/scenes/main.scene.json");
    fs::write(&stored, r#"{"name":"tampered"}"#).unwrap();

    let err = run_restore("base", &dir, false).expect_err("corrupted checkpoint must fail restore");
    assert_eq!(err.code, crate::EXIT_VALIDATION);
    assert!(
        err.message.contains("hash mismatch"),
        "expected hash mismatch error, got: {}",
        err.message
    );
    assert_eq!(fs::read_to_string(&live_scene).unwrap(), live_content);
    assert!(
        extra.is_file(),
        "untracked file must not be removed on failed restore"
    );
    let _ = fs::remove_dir_all(&dir);
}
