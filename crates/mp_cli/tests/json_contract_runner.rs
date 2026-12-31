//! Exit-code mapping and envelope ownership for `cargo run` forwarding.
//!
//! A compiled project owns its own `mp_runner` binary, so `mp sim` runs
//! `cargo run --package <pkg> -- sim ...`. Cargo reports build failures as
//! `101`, which is outside the documented `0–4` range, and a build that never
//! starts prints nothing on stdout. These tests pin both behaviours: the CLI
//! must still exit `4` with exactly one JSON object.

#[path = "fake_exe/mod.rs"]
mod fake_exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture_dir(tag: &str) -> TempDir {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-runner-contract-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    TempDir(dir)
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    std::fs::write(path, text).expect("write fixture");
}

/// A project that `compiled_runner` recognises: nearest `Cargo.toml` with
/// `[[bin]]` + an `mp_runner` dependency, a scene, and a `mindpalace.toml` so
/// the upward walk stops inside the fixture.
fn compiled_project(tag: &str) -> (TempDir, PathBuf) {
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

fn path_fixture(tag: &str, stub: bool) -> TempDir {
    let dir = fixture_dir(tag);
    if stub {
        std::fs::copy(mp(), fake_exe::exe_path(&dir, "cargo")).expect("copy cargo stub");
    }
    dir
}

fn run(args: &[&str], path_dir: &Path, prepend_existing: bool) -> Output {
    let path = if prepend_existing {
        fake_exe::prepend_path(path_dir)
    } else {
        fake_exe::isolated_path(path_dir)
    };
    Command::new(mp())
        .args(args)
        .env("PATH", path)
        .env_remove("CARGO")
        .env_remove("RUSTC_WRAPPER")
        .env("MP_CARGO", "this-value-must-be-ignored")
        .output()
        .expect("mp binary runs")
}

fn real_cargo_dir() -> PathBuf {
    Path::new(env!("CARGO"))
        .parent()
        .expect("cargo directory")
        .to_path_buf()
}

fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!("stdout must be exactly one JSON object ({error}): {text:?}")
    })
}

fn exit_101_cargo_dir(tag: &str) -> TempDir {
    let dir = fixture_dir(tag);
    fake_exe::compile(
        &dir,
        "cargo",
        r#"fn main() {
    eprintln!("error: simulated cargo failure");
    std::process::exit(101);
}
"#,
    );
    dir
}

#[test]
fn a_broken_build_exits_4_with_one_envelope() {
    // Hermetic fake cargo exits 101 with stderr diagnostic and empty stdout.
    let (_dir, scene) = compiled_project("broken-build");
    let fake_dir = exit_101_cargo_dir("broken-build-bin");
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &fake_dir,
        true,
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
        value["error"].as_str().is_some_and(|e| e.contains("101")),
        "expected raw exit code 101 in error envelope: {value}"
    );
}

#[test]
fn bogus_mp_cargo_cannot_override_real_cargo_for_test() {
    let root = fixture_dir("legacy");
    write(
        &root.join("Cargo.toml"),
        "[package]\nname='legacy'\nversion='0.1.0'\n[workspace]\n",
    );
    write(&root.join("src/lib.rs"), "#[test] fn runs() {}");
    let result = run(
        &["test", root.to_str().unwrap(), "--json"],
        &real_cargo_dir(),
        true,
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(stdout_json(&result)["ok"], true);
}

#[test]
fn a_missing_cargo_program_exits_4_with_one_envelope() {
    let (_dir, scene) = compiled_project("missing-cargo");
    let missing = path_fixture("missing-cargo-bin", false);
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &missing,
        false,
    );
    assert_eq!(output.status.code(), Some(4));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 4);
    assert!(
        value["error"].as_str().is_some_and(|text| !text.is_empty()),
        "a launch failure must populate the error field: {value}"
    );
}

#[test]
fn a_child_that_prints_nothing_still_yields_one_envelope() {
    // `mp` as the stub cargo rejects the unknown `run` subcommand and exits 1
    // without writing a report, because `--json` sits after `--`.
    let (_dir, scene) = compiled_project("silent-child");
    let stub_dir = path_fixture("silent-child-bin", true);
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &stub_dir,
        true,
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
    let stub_dir = path_fixture("text-mode-bin", true);
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1"],
        &stub_dir,
        true,
    );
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

#[test]
fn compiled_snap_matrix_forwards_desktop_profile_input_and_verbose() {
    let (_dir, scene) = compiled_project("matrix-forward");
    let input = scene.parent().unwrap().join("replay.json");
    write(&input, r#"{"events":[]}"#);
    let bin_dir = fixture_dir("matrix-forward-bin");
    let capture = bin_dir.join("cargo_args.txt");
    let capture_literal = format!("{:?}", capture.to_string_lossy());
    fake_exe::compile(
        &bin_dir,
        "cargo",
        &format!(
            r#"fn main() {{
    let args: Vec<String> = std::env::args().collect();
    std::fs::write({capture_literal}, args.join("\n")).unwrap();
    println!("{{{{\"ok\":true,\"served\":\"fake-cargo\"}}}}");
}}
"#
        ),
    );

    let output = run(
        &[
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--matrix",
            "--profile",
            "desktop",
            "--input",
            input.to_str().unwrap(),
            "--verbose",
            "--json",
        ],
        &bin_dir,
        true,
    );
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true, "{value}");

    let captured = std::fs::read_to_string(&capture).expect("fake cargo captured args");
    let parts: Vec<&str> = captured.lines().collect();
    assert!(
        parts
            .windows(2)
            .any(|pair| pair == ["--matrix-profile", "desktop"]),
        "matrix profile selector must be forwarded: {parts:?}"
    );
    assert!(
        parts.contains(&"--matrix"),
        "matrix mode must be forwarded: {parts:?}"
    );
    assert!(
        parts.contains(&"--verbose"),
        "--verbose must be forwarded: {parts:?}"
    );
    assert!(
        parts.contains(&"--json"),
        "--json must be forwarded: {parts:?}"
    );
    assert!(
        !parts.contains(&"--profile"),
        "desktop is a matrix selector, not a cargo profile: {parts:?}"
    );
    let input_index = parts
        .iter()
        .position(|part| *part == "--input")
        .expect("--input forwarded");
    let forwarded_input = parts.get(input_index + 1).expect("--input has a value");
    assert!(
        Path::new(forwarded_input).ends_with("replay.json"),
        "input replay path must be forwarded: {forwarded_input:?}"
    );
}
