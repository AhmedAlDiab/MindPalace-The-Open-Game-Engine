//! Integration regressions for `mp check` matrix audit counters.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mp-check-matrix-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

#[test]
fn check_preserves_failing_matrix_counts_and_aggregates_ui_problems_once() {
    let dir = fixture_dir("counts");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{
  "version": 1,
  "name": "check_matrix_counts",
  "canvas": { "width": 360, "height": 640, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [8, 8, 8, 8],
      "children": [
        { "name": "tiny_btn", "type": "button", "label": "A", "width": 40, "height": 40 }
      ]
    }
  },
  "root_entities": []
}"#,
    )
    .unwrap();

    let out = Command::new(mp())
        .args([
            "check",
            scene.to_str().unwrap(),
            "--ticks",
            "1",
            "--verbose",
            "--json",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    let json: serde_json::Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("bad json ({e}): {stdout}"));

    // The failing matrix audit keeps its child validation exit code.
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["ok"], false, "{json}");

    let stages = json["stages"].as_array().expect("stages array");
    let snap = stages
        .iter()
        .find(|stage| stage["name"] == "snap")
        .expect("snap stage");
    assert_eq!(snap["ok"], true, "{json}");
    let snap_problems = snap["ui_problems"]
        .as_u64()
        .expect("snap reports unsigned ui problem count");

    let matrix = stages
        .iter()
        .find(|stage| stage["name"] == "matrix")
        .expect("matrix stage");
    assert_eq!(matrix["ok"], false, "{json}");
    assert_eq!(matrix["exit_code"], 1, "{json}");
    assert_eq!(matrix["profile_count"], 4, "{json}");
    let violations = matrix["violation_count"]
        .as_u64()
        .expect("failing matrix reports unsigned violation count");
    assert_eq!(violations, 4, "{json}");
    assert_eq!(
        matrix["profiles"].as_array().map(Vec::len),
        Some(4),
        "verbose matrix stage preserves profile diagnostics: {json}"
    );
    assert_eq!(
        json["ui_problems"].as_u64(),
        Some(snap_problems + violations),
        "matrix violations aggregate into ui_problems exactly once: {json}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
