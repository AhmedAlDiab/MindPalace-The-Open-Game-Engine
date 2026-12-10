//! Contract tests for compact `--json` CLI output (Invariant #6).
//!
//! Every `--json` invocation must print exactly one JSON object on stdout —
//! no preamble, no progress noise — so agents can parse tool output in a
//! single cheap call. Error paths report `{"ok": false, ...}` on stdout
//! with the documented exit codes (1 validation, 3 `--expect` divergence).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mp-json-contract-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(mp())
        .args(args)
        .output()
        .expect("mp binary runs")
}

/// Parse stdout as one JSON object; fails on any preamble/noise lines.
fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    serde_json::from_str(text.trim())
        .unwrap_or_else(|error| panic!("stdout must be a single JSON object ({error}): {text:?}"))
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).expect("write fixture");
}

const MINIMAL_SCENE: &str = r#"{
  "version": 1,
  "name": "json-contract",
  "canvas": { "width": 270, "height": 600 },
  "root_entities": [{
    "id": 1,
    "name": "card",
    "components": {
      "Transform": { "x": 135.0, "y": 300.0 },
      "ShapeSdf": {
        "shape": "rounded_rect",
        "size": [180.0, 120.0],
        "corner_radius": 16.0,
        "fill": [0.2, 0.6, 0.9, 1.0]
      }
    }
  }]
}"#;

#[test]
fn validate_json_is_single_compact_object() {
    let dir = fixture_dir("validate-ok");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert!(value["file"].is_string());
}

#[test]
fn validate_json_failure_is_single_object_with_exit_1() {
    let dir = fixture_dir("validate-bad");
    let scene = dir.join("bad.scene.json");
    write(
        &scene,
        r#"{"version":1,"name":"bad","canvas":{"width":10,"height":10},"bogus":true}"#,
    );
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert!(value["errors"].is_array());
}

#[test]
fn sim_json_is_single_object_and_expect_divergence_exits_3() {
    let dir = fixture_dir("sim");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let ok = run(&[
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--json",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let value = stdout_json(&ok);
    assert_eq!(value["ok"], true);
    assert!(value["state_hash"].as_str().is_some_and(|h| !h.is_empty()));

    let divergent = run(&[
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--expect",
        "0000000000000000",
        "--json",
    ]);
    assert_eq!(divergent.status.code(), Some(3));
    let value = stdout_json(&divergent);
    assert_eq!(
        value["ok"], true,
        "divergence still reports the actual hash: {value}"
    );
    assert_ne!(value["state_hash"], "0000000000000000");
}

#[test]
fn snap_json_is_single_object() {
    let dir = fixture_dir("snap");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let out = dir.join("snap.png");
    let output = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert_eq!(value["width"], 270);
    assert!(out.is_file(), "snap wrote the PNG");
    // No UI in this scene: the diagnostics key must be omitted entirely.
    assert!(
        value.get("ui").is_none(),
        "ui diagnostics omitted without a ui doc: {value}"
    );
}
