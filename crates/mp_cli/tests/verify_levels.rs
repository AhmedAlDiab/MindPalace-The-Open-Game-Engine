//! CLI integration tests for `mp verify-levels`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

#[test]
fn verify_levels_declarative_and_jobs_zero_guard() {
    let dir = std::env::temp_dir().join(format!(
        "mp-verify-levels-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene = dir.join("main.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"vl","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();

    let ok = Command::new(mp())
        .args(["verify-levels", dir.to_str().unwrap(), "--json"])
        .output()
        .expect("run verify-levels");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["skipped"], true);
    assert_eq!(v["reason"], "no compiled solver");
    assert_eq!(v["total"], 0);
    assert_eq!(v["passed"], 0);
    assert_eq!(v["failed"], 0);
    assert_eq!(v["failures"], serde_json::json!([]));

    let bad = Command::new(mp())
        .args([
            "verify-levels",
            dir.to_str().unwrap(),
            "--jobs",
            "0",
            "--json",
        ])
        .output()
        .expect("run verify-levels --jobs 0");
    assert_eq!(bad.status.code(), Some(1));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_levels_compiled_runner_m2_arcade_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let m2 = repo.join("examples/m2_arcade");
    let out = Command::new(mp())
        .args(["verify-levels", m2.to_str().unwrap(), "--json"])
        .output()
        .expect("run verify-levels m2_arcade");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_ne!(
        v["skipped"],
        serde_json::json!(true),
        "compiled m2_arcade must not fall back to skipped declarative branch: {v}"
    );
    assert_eq!(v["total"], 0);
}
