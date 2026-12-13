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

fn path_fixture(tag: &str, stub: bool) -> PathBuf {
    let dir = fixture_dir(tag);
    if stub {
        let name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
        std::fs::copy(mp(), dir.join(name)).expect("copy cargo stub");
    }
    dir
}

fn run(args: &[&str], path_dir: &Path) -> Output {
    let path = if path_dir == real_cargo_dir() {
        std::env::join_paths(
            std::iter::once(path_dir.to_owned()).chain(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            )),
        )
        .unwrap()
    } else {
        path_dir.to_owned().into_os_string()
    };
    Command::new(mp())
        .args(args)
        .env("PATH", path)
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

#[test]
fn a_broken_build_exits_4_with_one_envelope() {
    // The stub cargo is the real cargo: the fixture's manifest points at a
    // missing path dependency, so cargo exits 101 with an empty stdout.
    let (_dir, scene) = compiled_project("broken-build");
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &real_cargo_dir(),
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
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(stdout_json(&result)["ok"], true);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_missing_cargo_program_exits_4_with_one_envelope() {
    let (_dir, scene) = compiled_project("missing-cargo");
    let missing = path_fixture("missing-cargo-bin", false);
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &missing,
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
    let stub_dir = path_fixture("silent-child-bin", true);
    let output = run(
        &["sim", scene.to_str().unwrap(), "--ticks", "1", "--json"],
        &stub_dir,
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
    let output = run(&["sim", scene.to_str().unwrap(), "--ticks", "1"], &stub_dir);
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
