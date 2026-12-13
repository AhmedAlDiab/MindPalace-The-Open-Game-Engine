//! Exit-code mapping and envelope ownership for `cargo run` forwarding.
//!
//! A compiled project owns its own `mp_runner` binary, so `mp sim` runs
//! `cargo run --package <pkg> -- sim ...`. Cargo reports build failures as
//! `101`, which is outside the documented `0–4` range, and a build that never
//! starts prints nothing on stdout. These tests pin both behaviours: the CLI
//! must still exit `4` with exactly one JSON object.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-runner-contract-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    std::fs::write(path, text).expect("write fixture");
}

/// A project that `compiled_runner` recognises: nearest `Cargo.toml` with
/// `[[bin]]` + an `mp_runner` dependency, a scene, and a `mindpalace.toml` so
/// the upward walk stops inside the fixture.
fn compiled_project(tag: &str) -> (PathBuf, PathBuf) {
    let dir = fixture_dir(tag);
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"stub\"\n\n[game]\nid = \"com.mindpalace.stub\"\n",
    );
    write(
        &dir.join("Cargo.toml"),
        // A path dependency that does not exist keeps cargo offline: it fails
        // while loading the manifest, before any registry is contacted.
        "[package]\nname = \"stub_game\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [[bin]]\nname = \"stub_game\"\npath = \"src/main.rs\"\n\n\
         [dependencies]\nmp_runner = { path = \"missing/mp_runner\" }\n",
    );
    write(&dir.join("src").join("main.rs"), "fn main() {}\n");
    let scene = dir.join("scenes").join("main.scene.json");
    write(
        &scene,
        r#"{"version":1,"name":"runner","canvas":{"width":270,"height":600},
            "root_entities":[{"id":1,"components":{"Transform":{"x":1.0,"y":2.0}}}]}"#,
    );
    (dir, scene)
}

fn run(args: &[&str], cargo: &str) -> Output {
    Command::new(mp())
        .args(args)
        .env("MP_CARGO", cargo)
        .output()
        .expect("mp binary runs")
}

fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!("stdout must be exactly one JSON object ({error}): {text:?}")
    })
}

#[test]
fn a_broken_build_exits_4_with_one_envelope() {
    // The stub cargo is the real cargo: the fixture's manifest points at a
    // missing path dependency, so cargo exits 101 with an empty stdout.
    let (_dir, scene) = compiled_project("broken-build");
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        env!("CARGO"),
    );
    assert_eq!(
        output.status.code(),
        Some(4),
        "cargo's 101 is not a documented exit code; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 4);
    assert!(
        value["error"]
            .as_str()
            .unwrap()
            .contains("exited 101 (mapped to exit 4)")
    );
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.contains("without writing a JSON report")),
        "the envelope explains that the child produced nothing: {value}"
    );
}

#[test]
fn a_missing_cargo_program_exits_4_with_one_envelope() {
    let (_dir, scene) = compiled_project("missing-cargo");
    let missing = std::env::temp_dir().join("mp-no-such-cargo-binary");
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        missing.to_str().unwrap(),
    );
    assert_eq!(output.status.code(), Some(4));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 4);
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|text| text.starts_with("could not launch")),
        "a launch failure is a toolchain error: {value}"
    );
}

#[test]
fn a_child_that_prints_nothing_still_yields_one_envelope() {
    // `mp` as the stub cargo rejects the unknown `run` subcommand and exits 1
    // without writing a report, because `--json` sits after `--`.
    let (_dir, scene) = compiled_project("silent-child");
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        mp(),
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "the child's documented code is preserved; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 1);
}

#[test]
fn text_mode_forwards_the_child_code_without_json() {
    let (_dir, scene) = compiled_project("text-mode");
    let output = run(&["sim", scene.to_str().unwrap(), "--ticks", "1"], mp());
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output.stdout.is_empty(),
        "no envelope without --json: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stderr.is_empty(),
        "the child's complaint is forwarded"
    );
}
