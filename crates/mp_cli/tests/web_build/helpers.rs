//! Shared fixtures and process helpers for `mp build web` / `mp doctor --web`.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static DIRS: AtomicUsize = AtomicUsize::new(0);

pub fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

/// Unique temporary directory removed when the test finishes.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new() -> Self {
        let n = DIRS.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("mp-web-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn join(&self, relative: &str) -> PathBuf {
        self.path.join(relative)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub const BASE_MANIFEST: &str = r#"[project]
name = "Web Demo"
main_scene = "scenes/main.scene.json"

[game]
id = "com.example.webdemo"
version = "0.1.0"
orientation = "portrait"

[features]
ads = false
ad_provider = "admob"
billing = false
play_games = false

[android]
min_sdk = 27
target_sdk = 36
version_code = 1
version_name = "0.1.0"
"#;

const BASE_CARGO: &str = r#"[package]
name = "web-demo"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
wasm-bindgen = "=0.2.130"
"#;

const BASE_LOCK: &str = r#"version = 3

[[package]]
name = "wasm-bindgen"
version = "0.2.130"
"#;

const MINIMAL_SCENE: &str = r#"{
  "version": 1,
  "name": "web-demo",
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

pub fn base_project(dir: &Path) {
    write_file(&dir.join("mindpalace.toml"), BASE_MANIFEST);
    write_file(&dir.join("Cargo.toml"), BASE_CARGO);
    write_file(&dir.join("Cargo.lock"), BASE_LOCK);
    write_file(&dir.join("scenes/main.scene.json"), MINIMAL_SCENE);
    write_file(&dir.join("assets/data/hello.txt"), "hello web bundle\n");
}

pub fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create fixture parent");
    }
    fs::write(path, text).expect("write fixture");
}

pub fn replace_in_file(path: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(path).expect("read fixture");
    assert!(
        text.contains(from),
        "`{from}` not found in {}",
        path.display()
    );
    write_file(path, &text.replacen(from, to, 1));
}

pub fn remove_file(path: &Path) {
    fs::remove_file(path).expect("remove fixture file");
}

pub fn run(args: &[&str]) -> Output {
    Command::new(mp()).args(args).output().expect("mp runs")
}

pub fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(mp())
        .current_dir(dir)
        .args(args)
        .output()
        .expect("mp runs")
}

pub fn run_with_env(args: &[&str], envs: &[(&str, OsString)]) -> Output {
    let mut command = Command::new(mp());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.args(args).output().expect("mp runs")
}

/// Parse stdout as exactly one JSON object, rejecting preamble or noise.
pub fn stdout_json(output: &Output) -> Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    let value: Value = serde_json::from_str(text.trim())
        .unwrap_or_else(|error| panic!("stdout must be a single JSON object ({error}): {text:?}"));
    assert!(value.is_object(), "stdout JSON must be an object: {value}");
    value
}

/// Assert the structured JSON failure envelope for web commands.
pub fn assert_failure(output: &Output, exit_code: i32, command: &str, error_class: &str) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(exit_code),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(output.stderr.is_empty(), "stderr must be empty: {stderr}");
    let value = stdout_json(output);
    assert_eq!(value["ok"], false, "{value}");
    assert_eq!(value["exit_code"], exit_code, "{value}");
    assert_eq!(value["command"], command, "{value}");
    assert_eq!(value["mode"], "web", "{value}");
    assert_eq!(value["error_class"], error_class, "{value}");
    let error = value["error"].as_str().expect("error string");
    assert!(
        !error.is_empty() && error.len() <= 1024,
        "error must be nonempty and bounded: {error:?}"
    );
    let hint = value["hint"].as_str().expect("hint string");
    assert!(!hint.is_empty(), "hint must be nonempty: {value}");
    value
}
