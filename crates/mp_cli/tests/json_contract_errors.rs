//! `--json` error-envelope contract (Invariant #6).
//!
//! Every failure must print **exactly one** JSON object on stdout carrying
//! `ok: false`, the documented `exit_code`, and an `error` string — including
//! clap usage errors and exit 2/4 paths that never reach a command body.
//! `stdout_json` parses the whole stream, so a second object or any log line
//! makes these tests fail.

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
        std::env::temp_dir().join(format!("mp-json-envelope-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(mp())
        .args(args)
        .output()
        .expect("mp binary runs")
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).expect("write fixture");
}

/// Parse stdout as one JSON object; fails on a second object or any noise.
fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!("stdout must be exactly one JSON object ({error}): {text:?}")
    })
}

/// Assert the shared envelope shape and return the parsed object.
fn envelope(output: &Output, code: i32) -> serde_json::Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(output);
    assert_eq!(
        value["ok"], false,
        "failure must not claim success: {value}"
    );
    assert_eq!(
        value["exit_code"], code,
        "exit_code mirrors the process: {value}"
    );
    assert!(
        value["error"].as_str().is_some_and(|text| !text.is_empty()),
        "every envelope carries a non-empty error string: {value}"
    );
    value
}

const MINIMAL_SCENE: &str = r#"{
  "version": 1,
  "name": "envelope",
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
fn usage_error_with_json_emits_one_envelope() {
    let output = run(&["sim", "--definitely-not-a-flag", "--json"]);
    let value = envelope(&output, 1);
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.contains("--definitely-not-a-flag")),
        "clap's complaint is forwarded as the first line: {value}"
    );
}

#[test]
fn usage_error_without_json_writes_nothing_to_stdout() {
    let output = run(&["sim", "--definitely-not-a-flag"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output.stdout.is_empty(),
        "text mode must not print JSON: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!output.stderr.is_empty());
}

#[test]
fn missing_asset_exits_2_with_one_envelope() {
    let dir = fixture_dir("missing-asset");
    let missing = dir.join("nope.scene.json");
    let output = run(&["sim", missing.to_str().unwrap(), "--json"]);
    let value = envelope(&output, 2);
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.contains("nope.scene.json")),
        "the error names the missing file: {value}"
    );
}

#[test]
fn text_mode_asset_error_stays_on_stderr() {
    let dir = fixture_dir("missing-asset-text");
    let missing = dir.join("nope.scene.json");
    let output = run(&["sim", missing.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stdout.is_empty(),
        "no JSON without --json: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("mp: "));
}

#[test]
fn argument_validation_exits_1_with_envelope() {
    let dir = fixture_dir("bad-date");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "1",
        "--date",
        "31-12-2026",
        "--json",
    ]);
    let value = envelope(&output, 1);
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.contains("--date")),
        "the hint keeps the accepted format: {value}"
    );
}

#[test]
fn expect_divergence_prints_one_object_not_two() {
    // `mp sim --expect` prints its own rich object; `main` must not append a
    // second fallback envelope, so stdout has to parse as a single value.
    let dir = fixture_dir("divergence");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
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
    let value = envelope(&output, 3);
    assert_eq!(value["expected"], "0000000000000000");
    assert_eq!(
        value["actual"], value["state_hash"],
        "divergence reports the actual hash once: {value}"
    );
    assert_ne!(value["state_hash"], "0000000000000000");
}

#[test]
fn diff_divergence_has_complete_json_envelope() {
    let dir = fixture_dir("diff-divergence");
    let a = dir.join("a.json");
    let b = dir.join("b.json");
    write(&a, r#"{"tick":1}"#);
    write(&b, r#"{"tick":2}"#);
    let value = envelope(
        &run(&["diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"]),
        3,
    );
    assert_eq!(value["total"], 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn toolchain_failure_exits_4_with_one_envelope() {
    // A project directory with no android/ shell fails before Gradle runs, so
    // this needs no Android toolchain.
    let dir = fixture_dir("build-noshell");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    write(&dir.join("scenes/main.scene.json"), MINIMAL_SCENE);
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"noshell\"\n\n[game]\nid = \"com.mindpalace.noshell\"\n\n[android]\nversion_code = 1\n",
    );
    let output = run(&[
        "build",
        "android",
        "--release",
        "--apk",
        "--json",
        dir.to_str().unwrap(),
    ]);
    let value = envelope(&output, 4);
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.contains("android")),
        "the error explains the missing Gradle shell: {value}"
    );
}

#[test]
fn envelope_error_is_a_single_line() {
    // Agents read the envelope; a multi-line message would be pasted into logs.
    let output = run(&["sim", "--definitely-not-a-flag", "--json"]);
    let value = stdout_json(&output);
    let message = value["error"].as_str().expect("error string");
    assert!(!message.contains('\n'), "one line only, got {message:?}");
}

#[test]
fn bisect_divergence_has_complete_json_envelope() {
    let dir = fixture_dir("bisect");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    write(&dir.join("good.json"), r#"{"events":[]}"#);
    write(
        &dir.join("bad.json"),
        r#"{"events":[{"tick":2,"target":1,"x":5.0,"y":6.0}]}"#,
    );
    let value = envelope(
        &run(&[
            "bisect",
            "--ticks",
            "5",
            "--input",
            dir.join("bad.json").to_str().unwrap(),
            "--baseline-input",
            dir.join("good.json").to_str().unwrap(),
            "--json",
            scene.to_str().unwrap(),
        ]),
        3,
    );
    assert_eq!(value["first_tick"], 2);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn api_diff_and_blocked_repair_have_complete_json_envelopes() {
    let dir = fixture_dir("doctor");
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname='custom'\n[game]\nid='org.example.custom'\n",
    );
    let path = dir.to_str().unwrap();
    envelope(&run(&["doctor", "--api-diff", "--json", path]), 2);
    let args = ["doctor", "--repair-shell", "--json", path];
    assert!(run(&args).status.success());
    write(&dir.join("android/app/build.gradle.kts"), "// custom\n");
    envelope(&run(&args), 1);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn test_failure_has_complete_json_envelope() {
    let dir = fixture_dir("test");
    write(
        &dir.join("Cargo.toml"),
        "[package]\nname='broken'\nversion='0.1.0'\n[lib]\npath='lib.rs'\n",
    );
    write(&dir.join("lib.rs"), "#[test] fn broken(){panic!()}");
    envelope(&run(&["test", "--json", dir.to_str().unwrap()]), 1);
    std::fs::remove_dir_all(dir).unwrap();
}
