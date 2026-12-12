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

#[path = "json_contract/launch_defaults.rs"]
mod launch_defaults;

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

#[test]
fn bake_font_json_reports_outputs_and_missing_glyphs() {
    let font = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
    let dir = fixture_dir("font-json");
    let out = dir.join("nested/font");
    for verbose in [false, true] {
        let mut args = vec![
            "bake",
            "font",
            font.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--charset",
            "A\u{10ffff}",
            "--size",
            "16",
            "--json",
        ];
        if verbose {
            args.push("--verbose");
        }
        let output = run(&args);
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(0), "{value}");
        assert!(output.stderr.is_empty(), "{:?}", output.stderr);
        assert_eq!(value["ok"], true);
        assert_eq!(value["glyphs"], 1);
        assert_eq!(value["missing"], serde_json::json!(["\u{10ffff}"]));
        assert!(value["width"].as_u64().unwrap() > 0);
        assert!(value["height"].as_u64().unwrap() > 0);
        for key in ["font_path", "rgba_path"] {
            assert!(Path::new(value[key].as_str().unwrap()).is_file());
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bake_font_json_failure_is_a_single_error_envelope() {
    let dir = fixture_dir("font-json-error");
    let input = dir.join("missing.ttf");
    let out = dir.join("font");
    for invalid_font in [false, true] {
        if invalid_font {
            write(&input, "not a font");
        }
        let output = run(&[
            "bake",
            "font",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--json",
        ]);
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(value["ok"], false);
        assert_eq!(value["exit_code"], 2);
        assert!(
            value["error"]
                .as_str()
                .is_some_and(|error| !error.is_empty())
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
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
fn manifest_typos_report_the_unknown_key_and_exit_one() {
    let dir = fixture_dir("manifest-typo");
    for table in [
        "",
        "[project]",
        "[game]",
        "[features]",
        "[android]",
        "[window]",
        "[sim]",
    ] {
        write(
            &dir.join("mindpalace.toml"),
            &format!("{table}\ntypo = true\n"),
        );
        let output = run(&["validate", dir.to_str().unwrap(), "--json"]);
        let report = stdout_json(&output);
        assert_eq!(output.status.code(), Some(1), "{table}: {report}");
        assert!(
            report["error"]
                .as_str()
                .unwrap()
                .contains("unknown field `typo`"),
            "{report}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn preview_reports_a_missing_explicit_shader_without_creating_it() {
    let dir = fixture_dir("preview-shader");
    let scene = dir.join("main.scene.json");
    let shader = dir.join("missing.wgsl");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "preview",
        scene.to_str().unwrap(),
        "--shader",
        shader.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing.wgsl"));
    assert!(!shader.exists());
    std::fs::remove_dir_all(dir).unwrap();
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
        value["ok"], false,
        "divergence must not report success: {value}"
    );
    assert_eq!(value["expected"], "0000000000000000");
    assert_eq!(value["actual"], value["state_hash"]);
    assert_ne!(value["state_hash"], "0000000000000000");
}

#[test]
fn sim_json_is_byte_identical_across_runs() {
    let dir = fixture_dir("sim-deterministic");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let args = [
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--json",
    ];
    let first = run(&args);
    let second = run(&args);
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(second.status.code(), Some(0));
    assert_eq!(
        first.stdout, second.stdout,
        "`mp sim --json` must not include wall-clock noise"
    );
    assert!(
        stdout_json(&first).get("elapsed_ms").is_none(),
        "elapsed_ms is opt-in via --timings"
    );
}

#[test]
fn invalid_cli_flags_exit_1_but_help_exits_0() {
    let invalid = run(&["sim", "--definitely-not-a-flag"]);
    assert_eq!(
        invalid.status.code(),
        Some(1),
        "clap usage errors use the validation exit code, stderr: {}",
        String::from_utf8_lossy(&invalid.stderr)
    );
    assert!(invalid.stdout.is_empty(), "no JSON on a usage error");

    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(!help.stdout.is_empty());
}

#[test]
fn validate_json_carries_hints_and_caps_errors() {
    let dir = fixture_dir("validate-hints");
    let scene = dir.join("bad.scene.json");
    // Unknown field + invalid enum: both must carry self-explaining hints.
    write(
        &scene,
        r#"{"version":1,"name":"bad","canvas":{"width":10,"height":10},
            "root_entities":[{"components":{"ShapeSdf":{"shape":"triangle","size":[10,10],"bogus":1}}}]}"#,
    );
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    let errors = value["errors"].as_array().expect("errors array");
    assert!(!errors.is_empty());
    let with_hint = errors
        .iter()
        .filter(|e| e["hint"].as_str().is_some_and(|h| !h.is_empty()))
        .count();
    assert!(with_hint >= 1, "expected a hint on the enum error: {value}");
    assert_eq!(errors[0]["hint"], "expected one of: rounded_rect, circle");
    assert_eq!(value["truncated"], false);
}

#[test]
fn validate_json_caps_error_count_at_fifty() {
    let dir = fixture_dir("validate-cap");
    let scene = dir.join("many.scene.json");
    let entities: Vec<String> = (0..60)
        .map(|i| format!(r#"{{"id":{i},"name":"","components":{{}}}}"#))
        .collect();
    let text = format!(
        r#"{{"version":1,"name":"many","canvas":{{"width":10,"height":10}},"root_entities":[{}]}}"#,
        entities.join(",")
    );
    write(&scene, &text);
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(output.status.code(), Some(1));
    let errors = value["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 50);
    assert!(errors.iter().all(|error| error["code"] == "EMPTY_NAME"));
    assert_eq!(value["truncated"], true);
}

#[test]
fn build_android_missing_shell_failure_is_quiet_json() {
    // A project dir without android/settings.gradle.kts must fail with the
    // structured failure shape (log_path may be null before any Gradle run,
    // but the key exists and stdout stays a single JSON object).
    let dir = fixture_dir("build-noshell");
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
    assert_eq!(
        output.status.code(),
        Some(4),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["error_class"], "toolchain");
    assert!(
        value["hint"].as_str().unwrap().contains("restore"),
        "{value}"
    );
    assert_eq!(value.get("log_path"), Some(&serde_json::Value::Null));
    assert!(value["error_excerpt"].is_array());
}

#[test]
fn validate_json_verbose_parses_cleanly() {
    let dir = fixture_dir("validate-verbose");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&["validate", "--json", "--verbose", scene.to_str().unwrap()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
}

#[test]
fn new_json_verbose_parses_cleanly() {
    let dir = fixture_dir("new-verbose");
    let project = dir.join("game");
    let output = run(&["new", project.to_str().unwrap(), "--json", "--verbose"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bench_json_verbose_parses_cleanly() {
    let output = run(&[
        "bench",
        "--quads",
        "16",
        "--frames",
        "2",
        "--json",
        "--verbose",
    ]);
    assert_bench_report(&output);
}

#[test]
fn diff_json_reports_ok_false_on_exit_3() {
    let dir = fixture_dir("diff-divergent");
    let left = dir.join("left.json");
    let right = dir.join("right.json");
    write(&left, r#"{"tick":1,"state":{"hp":3}}"#);
    write(&right, r#"{"tick":2,"state":{"hp":2}}"#);
    let output = run(&[
        "diff",
        left.to_str().unwrap(),
        right.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false, "exit 3 must never say ok: {value}");
    assert!(value["total"].as_u64().unwrap() > 0);
    assert_eq!(value["diffs"][0]["path"], "/state/hp");
}

#[test]
fn bench_json_reports_the_build_profile() {
    let output = run(&["bench", "--quads", "16", "--frames", "2", "--json"]);
    assert_bench_report(&output);
}

fn assert_bench_report(output: &Output) {
    let value = stdout_json(output);
    let debug = cfg!(debug_assertions);
    assert_eq!(value["profile"], if debug { "debug" } else { "release" });
    assert_eq!(value["timing_gate_applies"], !debug);
    if debug {
        assert!(value["note"].as_str().unwrap().contains("debug"));
    } else {
        assert!(value.get("note").is_none());
    }
    let passes = value["measured_ok"].as_bool().unwrap() || debug;
    assert_eq!(value["ok"], passes);
    assert_eq!(output.status.code(), Some(if passes { 0 } else { 4 }));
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
