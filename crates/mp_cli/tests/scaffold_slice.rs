//! Integration tests for `--template slice` vertical-slice starter.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

#[test]
fn slice_template_passes_matrix_and_day_one_verify_then_detects_drift() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-slice-it-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = repo_root();

    let new_out = Command::new(mp())
        .args([
            "--engine-path",
            root.to_str().unwrap(),
            "new",
            dir.to_str().unwrap(),
            "--template",
            "slice",
            "--json",
        ])
        .output()
        .expect("mp new --template slice");
    assert_eq!(
        new_out.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&new_out.stdout),
        String::from_utf8_lossy(&new_out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&new_out.stdout).expect("json");
    assert_eq!(report["ok"], true);
    assert_eq!(report["template"], "slice");
    assert!(
        report["project_dir"]
            .as_str()
            .unwrap()
            .contains("mp-slice-it-")
    );
    assert!(
        std::path::Path::new(report["entry_source"].as_str().unwrap()).ends_with("core/src/lib.rs")
    );
    assert!(
        std::path::Path::new(report["scene_path"].as_str().unwrap())
            .ends_with("scenes/main.scene.json")
    );

    let manifest = std::fs::read_to_string(dir.join("mindpalace.toml")).expect("read manifest");
    assert!(
        manifest.contains("ads = false"),
        "slice starter must keep ads disabled by default"
    );
    assert!(
        dir.join("goldens/main_t0_all.png").is_file(),
        "slice starter must embed goldens/main_t0_all.png"
    );
    let root_cargo = std::fs::read_to_string(dir.join("Cargo.toml")).expect("slice Cargo.toml");
    let parsed: toml::Value = toml::from_str(&root_cargo).expect("valid slice Cargo.toml");
    assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    assert!(!dir.join("rust-toolchain.toml").exists());
    assert!(root_cargo.contains("mindpalace-web"));
    assert!(root_cargo.contains("wasm-bindgen = \"=0.2.130\""));
    let entry = std::fs::read_to_string(dir.join("android/entry.rs")).expect("slice entry.rs");
    assert!(entry.contains("#[wasm_bindgen::prelude::wasm_bindgen(start)]"));
    assert!(entry.contains("mp_web::start_2d("));

    // 1. mp snap --matrix -> 0 violations
    let matrix_out = Command::new(mp())
        .args([
            "snap",
            "--scene",
            dir.to_str().unwrap(),
            "--matrix",
            "--json",
        ])
        .output()
        .expect("mp snap --matrix");
    assert_eq!(
        matrix_out.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&matrix_out.stdout),
        String::from_utf8_lossy(&matrix_out.stderr)
    );
    let matrix: serde_json::Value =
        serde_json::from_slice(&matrix_out.stdout).expect("matrix json");
    assert_eq!(matrix["ok"], true);
    assert_eq!(matrix["violation_count"], 0);

    // 2. Day-1 mp verify -> exit 0 out of the box
    let verify_out = Command::new(mp())
        .args(["verify", dir.to_str().unwrap(), "--json"])
        .output()
        .expect("mp verify day-1");
    assert_eq!(
        verify_out.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&verify_out.stdout),
        String::from_utf8_lossy(&verify_out.stderr)
    );
    let verify: serde_json::Value =
        serde_json::from_slice(&verify_out.stdout).expect("verify json");
    assert_eq!(verify["ok"], true);
    assert_eq!(verify["updated"], false);
    let diff_pct = verify["diff_pct"].as_f64().expect("diff_pct");
    assert!(
        diff_pct <= mp_tools::golden_corpus::CORPUS_TOLERANCE_PCT,
        "day-1 diff_pct {diff_pct} exceeded tolerance {}",
        mp_tools::golden_corpus::CORPUS_TOLERANCE_PCT
    );

    // 3. Mutate scene pixel color -> mp verify exits 3
    let scene_path = dir.join("scenes/main.scene.json");
    let scene = std::fs::read_to_string(&scene_path).expect("read scene");
    let mutated = scene.replace("[0.30, 0.82, 0.98, 1.0]", "[0.95, 0.15, 0.85, 1.0]");
    assert_ne!(scene, mutated);
    std::fs::write(&scene_path, mutated).expect("write mutated scene");

    let drift_out = Command::new(mp())
        .args(["verify", dir.to_str().unwrap(), "--json"])
        .output()
        .expect("mp verify drift");
    assert_eq!(
        drift_out.status.code(),
        Some(3),
        "{}\n{}",
        String::from_utf8_lossy(&drift_out.stdout),
        String::from_utf8_lossy(&drift_out.stderr)
    );
    let drift: serde_json::Value = serde_json::from_slice(&drift_out.stdout).expect("drift json");
    assert_eq!(drift["ok"], false);
    assert!(drift["diff_pct"].as_f64().unwrap() > 0.1);

    // 4. Execute the generated core crate's unit test offline (scene path + serde_json + restart persistence)
    let core_test = Command::new("cargo")
        .current_dir(&dir)
        .args(["test", "--offline", "-j", "1", "--lib", "-p"])
        .arg(format!(
            "{}-core",
            dir.file_name().unwrap().to_str().unwrap()
        ))
        .output()
        .expect("cargo test generated slice core crate");
    assert_eq!(
        core_test.status.code(),
        Some(0),
        "generated core test failed:\n{}\n{}",
        String::from_utf8_lossy(&core_test.stdout),
        String::from_utf8_lossy(&core_test.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}
