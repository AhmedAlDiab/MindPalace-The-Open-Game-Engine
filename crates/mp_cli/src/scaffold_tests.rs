use super::*;

#[test]
fn crates_io_mode_emits_versioned_deps_and_msrv() {
    let root = std::env::temp_dir().join(format!("mp-crates-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "demo").unwrap();
    write_rust_project_with_mode(&root, "demo", EngineDepMode::CratesIo("0.22.0")).unwrap();
    assert!(!root.join("rust-toolchain.toml").exists());
    for rel in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        let parsed: toml::Value =
            toml::from_str(&text).unwrap_or_else(|e| panic!("invalid TOML in {rel}: {e}\n{text}"));
        assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    }
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains(r#"package = "mindpalace-runtime", version = "0.22.0""#));
    assert!(cargo.contains(r#"package = "mindpalace-web", version = "0.22.0""#));
    let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
    assert!(host_cargo.contains(
        r#"[target.'cfg(not(all(target_arch = "wasm32", target_os = "unknown")))'.dependencies]"#
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn compiled_templates_gate_desktop_audio_in_host_cargo() {
    for template in ["rust", "luau", "3d", "slice"] {
        let root = std::env::temp_dir().join(format!(
            "mp-no-audio-tmpl-{template}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        crate::project::scaffold(&root, "demo-audio").unwrap();
        let mode = EngineDepMode::CratesIo("0.22.0");
        match template {
            "rust" => write_rust_project_with_mode(&root, "demo-audio", mode).unwrap(),
            "luau" => crate::scaffold_luau::write_luau_project_with_mode(&root, "demo-audio", mode)
                .unwrap(),
            "3d" => {
                crate::scaffold_3d::write_3d_project_with_mode(&root, "demo-audio", mode).unwrap()
            }
            "slice" => {
                crate::scaffold_slice::write_slice_project_with_mode(&root, "demo-audio", mode)
                    .unwrap()
            }
            _ => unreachable!(),
        }
        let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
        let parsed: toml::Value = toml::from_str(&host_cargo)
            .unwrap_or_else(|e| panic!("invalid host/Cargo.toml for {template}: {e}"));
        assert_eq!(
            parsed["features"]["default"][0].as_str(),
            Some("desktop-audio"),
            "{template}: host default feature"
        );
        assert_eq!(
            parsed["features"]["desktop-audio"][0].as_str(),
            Some("mp_runner/desktop-cpal"),
            "{template}: desktop-audio feature"
        );
        assert!(
            host_cargo.contains("default-features = false"),
            "{template}: mindpalace-runner must set default-features = false"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
