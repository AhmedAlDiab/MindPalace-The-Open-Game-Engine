//! Integration tests for standalone `mp new --genre arcade|puzzle|grid|card` skeletons.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-genre-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn all_four_genres_scaffold_validate_and_simulate() {
    let mp = env!("CARGO_BIN_EXE_mp");
    for genre in ["arcade", "puzzle", "grid", "card"] {
        let root = temp_dir(genre);
        let new_out = Command::new(mp)
            .args(["new", root.to_str().unwrap(), "--genre", genre, "--json"])
            .output()
            .unwrap();
        assert!(
            new_out.status.success(),
            "new --genre {genre} failed: {}",
            String::from_utf8_lossy(&new_out.stdout)
        );
        let new_json: serde_json::Value = serde_json::from_slice(&new_out.stdout).unwrap();
        assert_eq!(new_json["ok"], true);
        assert_eq!(new_json["genre"], genre);

        let val_out = Command::new(mp)
            .args(["validate", root.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert!(
            val_out.status.success(),
            "validate {genre} failed: {}",
            String::from_utf8_lossy(&val_out.stdout)
        );

        let sim_out = Command::new(mp)
            .args(["sim", root.to_str().unwrap(), "--ticks", "5", "--json"])
            .output()
            .unwrap();
        assert!(
            sim_out.status.success(),
            "sim {genre} failed: {}",
            String::from_utf8_lossy(&sim_out.stdout)
        );
        let sim_json: serde_json::Value = serde_json::from_slice(&sim_out.stdout).unwrap();
        assert_eq!(sim_json["ok"], true);
        if genre == "grid" {
            assert_eq!(sim_json["entities"], 16);
        }

        let matrix_out = Command::new(mp)
            .args([
                "snap",
                "--scene",
                root.to_str().unwrap(),
                "--matrix",
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            matrix_out.status.success(),
            "snap --matrix {genre} failed: {}",
            String::from_utf8_lossy(&matrix_out.stdout)
        );
        let matrix_json: serde_json::Value = serde_json::from_slice(&matrix_out.stdout).unwrap();
        assert_eq!(matrix_json["ok"], true);
        assert_eq!(matrix_json["violation_count"], 0);

        let check_out = Command::new(mp)
            .args(["check", root.to_str().unwrap(), "--ticks", "5", "--json"])
            .output()
            .unwrap();
        assert!(
            check_out.status.success(),
            "check {genre} failed: {}",
            String::from_utf8_lossy(&check_out.stdout)
        );
        let check_json: serde_json::Value = serde_json::from_slice(&check_out.stdout).unwrap();
        assert_eq!(check_json["ok"], true);
        assert!(
            check_json["stages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["name"] == "matrix" && s["ok"] == true && s["violation_count"] == 0),
            "check {genre} missing passing matrix stage: {check_json}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn unknown_genre_fails_before_creating_files() {
    let mp = env!("CARGO_BIN_EXE_mp");
    let root = temp_dir("bogus");
    let out = Command::new(mp)
        .args(["new", root.to_str().unwrap(), "--genre", "bogus", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(!root.exists());
}

#[test]
fn rust_and_3d_templates_emit_wasm32_web_entrypoints() {
    let mp = env!("CARGO_BIN_EXE_mp");
    for (tpl, entry_rel, expected_fn) in [
        ("rust", "android/entry.rs", "mp_web::start_2d("),
        ("3d", "src/lib.rs", "mp_web::start_3d("),
    ] {
        let root = temp_dir(&format!("wasm-{tpl}"));
        let out = Command::new(mp)
            .args(["new", root.to_str().unwrap(), "--template", tpl, "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{tpl}: {:?}", out.stderr);
        let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let parsed: toml::Value = toml::from_str(&cargo).expect("valid Cargo.toml");
        assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
        assert!(!root.join("rust-toolchain.toml").exists());
        assert!(cargo.contains("mindpalace-web"), "{tpl}: {cargo}");
        assert!(
            cargo.contains("wasm-bindgen = \"=0.2.130\""),
            "{tpl}: {cargo}"
        );
        let entry = std::fs::read_to_string(root.join(entry_rel)).unwrap();
        assert!(entry.contains("#[wasm_bindgen::prelude::wasm_bindgen(start)]"));
        assert!(entry.contains(expected_fn), "{tpl}: {entry}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn mp_new_supports_orientation_and_canvas_overrides() {
    let root = temp_dir("layout-override");
    let _ = std::fs::remove_dir_all(&root);
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args([
            "new",
            root.to_str().unwrap(),
            "--template",
            "empty",
            "--orientation",
            "landscape",
            "--canvas",
            "960x544",
            "--json",
        ])
        .output()
        .expect("run mp new");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let manifest = std::fs::read_to_string(root.join("mindpalace.toml")).unwrap();
    assert!(
        manifest.contains("orientation = \"landscape\""),
        "{manifest}"
    );
    let scene: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("scenes/main.scene.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(scene["canvas"]["width"], 960);
    assert_eq!(scene["canvas"]["height"], 544);
    let _ = std::fs::remove_dir_all(&root);
}
