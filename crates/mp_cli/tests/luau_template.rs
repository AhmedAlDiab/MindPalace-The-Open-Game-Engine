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
    assert!(!dest.join("rust-toolchain.toml").exists());
    for rel in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
        let toml = std::fs::read_to_string(dest.join(rel)).unwrap();
        assert!(toml.contains("rust-version = \"1.96.0\""), "{rel}: {toml}");
    }
    let host = std::fs::read_to_string(dest.join("host/Cargo.toml")).unwrap();
    assert!(host.contains("features = [\"scripting\"]"), "{host}");
    let root_cargo = std::fs::read_to_string(dest.join("Cargo.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&root_cargo).expect("valid luau Cargo.toml");
    assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    assert!(root_cargo.contains("features = [\"scripting\"]"));
    let entry = std::fs::read_to_string(dest.join("android/entry.rs")).unwrap();
    assert!(entry.contains("mod web;"));
    assert!(!entry.contains("pub fn start("));
    assert!(
        std::fs::read_to_string(dest.join("src/web.rs"))
            .unwrap()
            .contains("mp_web::start_scripted()")
    );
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

#[test]
fn script_check_and_verify_handle_missing_luau_analyze_skip_and_require() {
    let tmp = TempDir::new("require");
    std::fs::write(
        tmp.path().join("mindpalace.toml"),
        "[project]\nname = \"luau-gate\"\nmain_scene = \"scenes/main.scene.json\"\n[features]\nscripting = true\n[scripting]\nentry = \"scripts/main.luau\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("scripts")).unwrap();
    std::fs::create_dir_all(tmp.path().join("scenes")).unwrap();
    std::fs::write(
        tmp.path().join("scripts/main.luau"),
        "--!strict\nlocal M = {}\nreturn M\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("scenes/main.scene.json"),
        r#"{"version":1,"name":"g","canvas":{"width":120,"height":120,"background":[0.05,0.05,0.08,1.0]},"root_entities":[{"id":1,"name":"box","components":{"Transform":{"x":60.0,"y":60.0},"ShapeSdf":{"shape":"circle","size":[40.0,40.0],"fill":[0.2,0.8,1.0,1.0]}}}]}"#,
    )
    .unwrap();

    // 1. Optional mode with empty PATH (luau-analyze guaranteed absent): exits 0, skipped=true
    let opt = Command::new(mp_bin())
        .env("PATH", "")
        .env_remove("MP_REQUIRE_LUAU_ANALYZER")
        .args([
            "script",
            "check",
            "--json",
            &tmp.path().display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        opt.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&opt.stdout)
    );
    let opt_json: Value = serde_json::from_slice(&opt.stdout).unwrap();
    assert_eq!(opt_json["ok"], true);
    assert_eq!(opt_json["luau_analyze"]["skipped"], true);
    assert_eq!(
        opt_json["luau_analyze"]["reason"],
        "luau-analyze not installed"
    );

    // 2. --require flag with empty PATH: exits 4
    let req = Command::new(mp_bin())
        .env("PATH", "")
        .env_remove("MP_REQUIRE_LUAU_ANALYZER")
        .args([
            "script",
            "check",
            "--require",
            "--json",
            &tmp.path().display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        req.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&req.stdout)
    );
    let req_json: Value = serde_json::from_slice(&req.stdout).unwrap();
    assert_eq!(req_json["ok"], false);
    assert_eq!(req_json["exit_code"], 4);

    // 3. MP_REQUIRE_LUAU_ANALYZER=1 with empty PATH: exits 4
    let env_req = Command::new(mp_bin())
        .env("PATH", "")
        .env("MP_REQUIRE_LUAU_ANALYZER", "1")
        .args([
            "script",
            "check",
            "--json",
            &tmp.path().display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(env_req.status.code(), Some(4));

    // 4. mp verify on scripting project with MP_REQUIRE_LUAU_ANALYZER=1 and empty PATH: exits 4
    let ver_req = Command::new(mp_bin())
        .env("PATH", "")
        .env("MP_REQUIRE_LUAU_ANALYZER", "1")
        .args([
            "verify",
            &tmp.path().display().to_string(),
            "--update",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ver_req.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&ver_req.stdout)
    );

    // 5. mp verify without require: passes and records luau_analyze.skipped=true
    let ver_opt = Command::new(mp_bin())
        .env("PATH", "")
        .env_remove("MP_REQUIRE_LUAU_ANALYZER")
        .args([
            "verify",
            &tmp.path().display().to_string(),
            "--update",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ver_opt.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ver_opt.stdout)
    );
    let ver_json: Value = serde_json::from_slice(&ver_opt.stdout).unwrap();
    assert_eq!(ver_json["ok"], true);
    assert_eq!(ver_json["script_check"]["luau_analyze"]["skipped"], true);
}
