use std::path::PathBuf;
use std::process::Command;

#[test]
fn template_3d_scaffolds_hyphenated_project_with_render_stage() {
    let mp = env!("CARGO_BIN_EXE_mp");
    let engine_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let dir = std::env::temp_dir().join(format!("mp-template-3d-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let out = Command::new(mp)
        .env("MP_ENGINE_ROOT", &engine_root)
        .args([
            "new",
            dir.to_str().unwrap(),
            "--name",
            "my-3d-game",
            "--template",
            "3d",
            "--json",
        ])
        .output()
        .expect("run mp new --template 3d");
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["template"], "3d");
    assert_eq!(json["android"], true);

    let lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    assert!(lib.contains("pub use my_3d_game_core::My3dGame;"));
    assert!(lib.contains("mp_player_host::android_entry!(My3dGame);"));
    assert!(!dir.join("src/android_host.rs").exists());

    let core_cargo = std::fs::read_to_string(dir.join("core/Cargo.toml")).unwrap();
    assert!(core_cargo.contains("name = \"my-3d-game-core\""));
    assert!(core_cargo.contains("mp_render_3d"));

    let core_lib = std::fs::read_to_string(dir.join("core/src/lib.rs")).unwrap();
    assert!(core_lib.contains("impl GamePlugin for My3dGame"));
    assert!(core_lib.contains("fn render_stage("));
    assert!(core_lib.contains("fn render_stage_async"));
    assert!(core_lib.contains("Renderer3D::new_async"));
    assert!(!core_lib.contains(
        "#[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n    fn render_stage("
    ));
    assert!(core_lib.contains("DrawList3D"));

    let host_main = std::fs::read_to_string(dir.join("host/src/main.rs")).unwrap();
    assert!(host_main.contains("use my_3d_game_core::My3dGame;"));
    assert!(host_main.contains("mp_runner::host::run::<My3dGame>()"));

    let _ = std::fs::remove_dir_all(&dir);
}
