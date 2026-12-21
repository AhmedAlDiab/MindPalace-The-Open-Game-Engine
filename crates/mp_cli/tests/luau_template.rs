//! E2E tests for Stage 1 Luau script checks in `mp check` and `mp new --template luau`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("mp-luau-test-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn run_mp(args: &[&str]) -> (i32, Value) {
    let output = Command::new(mp_bin()).args(args).output().expect("run mp");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: Value = serde_json::from_str(&stdout).unwrap_or_else(|err| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!("invalid JSON from `mp {args:?}` (exit {code}): {err}\nstdout: {stdout}\nstderr: {stderr}");
    });
    (code, json)
}

#[test]
fn check_reports_stage1_script_diagnostics_before_cargo() {
    let tmp = TempDir::new("diags");
    std::fs::write(
        tmp.path().join("mindpalace.toml"),
        "[project]\nname = \"bad-luau\"\n[features]\nscripting = true\n[scripting]\nentry = \"scripts/main.luau\"\n",
    )
    .expect("write manifest");
    std::fs::create_dir_all(tmp.path().join("scripts")).expect("mkdir scripts");

    // 1. Missing --!strict header
    std::fs::write(
        tmp.path().join("scripts/main.luau"),
        "local M = {}\nreturn M\n",
    )
    .expect("write script");
    let (code, out) = run_mp(&["check", "--json", &tmp.path().display().to_string()]);
    assert_eq!(code, 1);
    let stage = &out["stages"][0];
    assert_eq!(stage["name"], "script");
    assert_eq!(stage["ok"], false);
    assert_eq!(stage["diagnostics"][0]["code"], "MP_SCRIPT_STRICT_MISSING");

    // 2. Banned math.random()
    std::fs::write(
        tmp.path().join("scripts/main.luau"),
        "--!strict\nlocal r = math.random()\nreturn { r = r }\n",
    )
    .expect("write script");
    let (code, out) = run_mp(&["check", "--json", &tmp.path().display().to_string()]);
    assert_eq!(code, 1);
    assert_eq!(
        out["stages"][0]["diagnostics"][0]["code"],
        "MP_SCRIPT_PURITY"
    );

    // 3. Syntax error
    std::fs::write(
        tmp.path().join("scripts/main.luau"),
        "--!strict\nlocal M = {}\nfunction broken(\nreturn M\n",
    )
    .expect("write script");
    let (code, out) = run_mp(&["check", "--json", &tmp.path().display().to_string()]);
    assert_eq!(code, 1);
    let diag = &out["stages"][0]["diagnostics"][0];
    assert_eq!(diag["code"], "MP_SCRIPT_SYNTAX");
    assert!(diag["line"].as_u64().unwrap_or(0) >= 3);
}

#[test]
fn new_template_luau_scaffolds_and_simulates_deterministically() {
    let tmp = TempDir::new("scaffold");
    let dest = tmp.path().join("my_luau_game");
    let engine = repo_root();
    let (code, out) = run_mp(&[
        "new",
        &dest.display().to_string(),
        "--template",
        "luau",
        "--engine-path",
        &engine.display().to_string(),
        "--json",
    ]);
    assert_eq!(code, 0, "mp new failed: {out}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["template"], "luau");
    assert!(dest.join("scripts/main.luau").is_file());
    assert!(
        std::fs::read_to_string(dest.join("mindpalace.toml"))
            .unwrap()
            .contains("scripting = true")
    );

    let (code, val) = run_mp(&["validate", "--json", &dest.display().to_string()]);
    assert_eq!(code, 0, "validate failed: {val}");
    assert_eq!(val["ok"], true);

    let (code_a, sim_a) = run_mp(&[
        "sim",
        "--json",
        "--ticks",
        "30",
        "--seed",
        "42",
        &dest.display().to_string(),
    ]);
    let (code_b, sim_b) = run_mp(&[
        "sim",
        "--json",
        "--ticks",
        "30",
        "--seed",
        "42",
        &dest.display().to_string(),
    ]);
    assert_eq!(code_a, 0, "sim a failed: {sim_a}");
    assert_eq!(code_b, 0, "sim b failed: {sim_b}");
    assert_eq!(sim_a["state_hash"], sim_b["state_hash"]);
}
