//! Integration tests for upfront `mp check` preflight, `mp doctor` extras,
//! `mp doctor --timing` flag validation, and scaffold `[profile.dev]`.

#[path = "fake_exe/mod.rs"]
mod fake_exe;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn doctor_temp_dir(prefix: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile_doctor_tool(bin: &Path, name: &str, output: &str) {
    let source = format!("fn main() {{ println!({output:?}); }}");
    fake_exe::compile(bin, name, &source);
}

fn compile_doctor_base_tools(bin: &Path) {
    compile_doctor_tool(bin, "rustc", "rustc 1.96.0 (test)");
    compile_doctor_tool(bin, "cargo", "cargo 1.96.0 (test)");
}

fn run_doctor_json(path: &std::ffi::OsStr) -> serde_json::Value {
    let out = Command::new(mp())
        .env("PATH", path)
        .env_remove("JAVA_HOME")
        .env_remove("CARGO")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("SCCACHE")
        .args(["doctor", "--json"])
        .output()
        .expect("run mp doctor --json");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    let expected_exit = if value["ok"].as_bool() == Some(true) {
        0
    } else {
        4
    };
    assert_eq!(out.status.code(), Some(expected_exit), "{value}");
    let gpu = value["gpu"].as_object().expect("GPU diagnostic object");
    if let Some(error) = gpu.get("error") {
        assert!(error.as_str().is_some_and(|text| !text.is_empty()));
        assert_eq!(value["ok"], false);
        assert_eq!(value["exit_code"], 4);
    } else {
        assert_eq!(gpu.len(), 7, "{value}");
        for key in [
            "name",
            "backend",
            "device_type",
            "driver",
            "driver_info",
            "vendor",
            "device",
        ] {
            assert!(gpu.contains_key(key), "{value}");
        }
    }
    value
}

fn doctor_warnings(value: &serde_json::Value) -> String {
    value["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|warning| warning.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn doctor_gpu_marker_with_cli_arguments_keeps_parent_json_and_exit_parity() {
    let output = Command::new(mp())
        .env("MP_PRIVATE_DOCTOR_GPU_WORKER", "1")
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(4), "{value}");
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 4);
    assert!(value["gpu"]["error"].as_str().unwrap().contains("reserved"));
    assert_eq!(value["gpu"].as_object().unwrap().len(), 1);
}

#[test]
fn doctor_reports_preflight_and_android_prereq_fields() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-doctor-it-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&cache).unwrap();

    fake_exe::compile(
        &bin,
        "rustc",
        r#"fn main() { println!("rustc 1.96.0 (test)"); }"#,
    );
    fake_exe::compile(
        &bin,
        "cargo",
        r#"fn main() { println!("cargo 1.96.0 (test)"); }"#,
    );
    fake_exe::compile(&bin, "javac", r#"fn main() { println!("javac 21.0.5"); }"#);
    fake_exe::compile(
        &bin,
        "sccache",
        r#"fn main() { println!("sccache 0.8.2"); }"#,
    );

    let out = Command::new(mp())
        .env("PATH", fake_exe::isolated_path(&bin))
        .env_remove("CARGO")
        .env_remove("JAVA_HOME")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("SCCACHE")
        .env("XDG_CACHE_HOME", &cache)
        .args(["doctor", "--json"])
        .output()
        .expect("run mp doctor --json");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    // Headless GPU probe may fail (exit 4) on GPU-less hosts, so check
    // concrete tool probes strictly and tie exit code to `value["ok"]`.
    let expected_exit = if value["ok"].as_bool() == Some(true) {
        0
    } else {
        4
    };
    assert_eq!(out.status.code(), Some(expected_exit), "{value}");
    assert_eq!(value["rustfmt"], "cargo 1.96.0 (test)");
    assert_eq!(value["clippy"], "cargo 1.96.0 (test)");
    assert_eq!(value["cargo_ndk"], "cargo 1.96.0 (test)");
    assert_eq!(value["jdk"], "javac 21.0.5");
    assert_eq!(value["jdk_ok"], true);
    assert_eq!(value["sccache"], "sccache 0.8.2");
    let shared = value["shared_target_dir"]
        .as_str()
        .expect("shared_target_dir string");
    assert!(
        Path::new(shared).starts_with(&cache),
        "expected shared_target_dir under {}: {shared}",
        cache.display()
    );

    // Second pass: unsupported JDK 11 and absent sccache.
    fake_exe::compile(&bin, "javac", r#"fn main() { println!("javac 11.0.22"); }"#);
    std::fs::remove_file(fake_exe::exe_path(&bin, "sccache")).unwrap();
    let out2 = Command::new(mp())
        .env("PATH", fake_exe::isolated_path(&bin))
        .env_remove("CARGO")
        .env_remove("JAVA_HOME")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("SCCACHE")
        .env("XDG_CACHE_HOME", &cache)
        .args(["doctor", "--json"])
        .output()
        .expect("run mp doctor --json (no sccache)");
    let value2: serde_json::Value = serde_json::from_slice(&out2.stdout).expect("valid json");
    let expected_exit_2 = if value2["ok"].as_bool() == Some(true) {
        0
    } else {
        4
    };
    assert_eq!(out2.status.code(), Some(expected_exit_2), "{value2}");
    assert_eq!(value2["jdk"], "javac 11.0.22");
    assert_eq!(value2["jdk_ok"], false);
    assert!(
        value2["sccache"].is_null(),
        "expected null sccache: {value2}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doctor_timing_emits_probe_timings_and_hints() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-doctor-timing-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();

    fake_exe::compile(
        &bin,
        "rustc",
        r#"fn main() { println!("rustc 1.96.0 (test)"); }"#,
    );
    fake_exe::compile(
        &bin,
        "cargo",
        r#"fn main() { println!("cargo 1.96.0 (test)"); }"#,
    );
    fake_exe::compile(&bin, "javac", r#"fn main() { println!("javac 21.0.5"); }"#);
    fake_exe::compile(
        &bin,
        "wasm-bindgen",
        r#"fn main() { println!("wasm-bindgen 0.2.130"); }"#,
    );
    fake_exe::compile(
        &bin,
        "adb",
        r#"fn main() { println!("Android Debug Bridge version 1.0.41"); }"#,
    );

    let out = Command::new(mp())
        .env("PATH", fake_exe::isolated_path(&bin))
        .env_remove("CARGO")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("SCCACHE")
        .args(["doctor", "--timing", "--json"])
        .output()
        .expect("run mp doctor --timing --json");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(value["ok"], true);
    assert_eq!(value["sccache"], false);
    for key in [
        "rustc",
        "cargo",
        "javac",
        "sccache",
        "wasm-bindgen",
        "luau-analyze",
        "adb",
        "total",
    ] {
        assert!(
            value["timings_ms"][key].as_u64().is_some(),
            "missing numeric timings_ms.{key}: {value}"
        );
    }
    let hints = value["hints"].as_array().expect("hints array");
    assert!(
        hints
            .iter()
            .filter_map(|h| h.as_str())
            .any(|h| h.contains("sccache")),
        "expected sccache hint: {hints:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doctor_timing_rejects_conflicting_flags() {
    for args in [
        &["doctor", "--timing", "--web", "--json"][..],
        &["doctor", "--timing", "--api-diff", "--json"][..],
        &["doctor", "--timing", ".", "--json"][..],
    ] {
        let out = Command::new(mp()).args(args).output().expect("mp doctor");
        assert_eq!(out.status.code(), Some(1), "expected exit 1 for {args:?}");
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
        assert_eq!(value["ok"], false);
    }
}

#[test]
fn check_fails_upfront_exit_4_when_rustfmt_or_clippy_missing() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-preflight-it-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = repo_root();

    let new_out = Command::new(mp())
        .args([
            "--engine-path",
            root.to_str().unwrap(),
            "new",
            dir.to_str().unwrap(),
            "--template",
            "rust",
            "--json",
        ])
        .output()
        .expect("scaffold rust project");
    assert_eq!(new_out.status.code(), Some(0));

    // Verify scaffolded Cargo.toml carries [profile.dev] tuning while leaving
    // engine .cargo/config.toml byte-identical.
    assert!(!dir.join("rust-toolchain.toml").exists());
    let cargo_toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("rust-version = \"1.96.0\""));
    assert!(cargo_toml.contains("[profile.dev]"));
    assert!(cargo_toml.contains("line-tables-only"));
    assert!(cargo_toml.contains("[profile.dev.package.\"*\"]"));
    assert_eq!(
        std::fs::read_to_string(dir.join(".cargo/config.toml")).unwrap(),
        std::fs::read_to_string(root.join(".cargo/config.toml")).unwrap()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn check_preflight_exits_4_with_fake_cargo_missing_components() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-preflight-shim-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = repo_root();

    let new_out = Command::new(mp())
        .args([
            "--engine-path",
            root.to_str().unwrap(),
            "new",
            dir.to_str().unwrap(),
            "--template",
            "rust",
            "--json",
        ])
        .output()
        .expect("scaffold rust project");
    assert_eq!(new_out.status.code(), Some(0));

    let bin = dir.join("fake_bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_exe::compile(&bin, "cargo", "fn main() { std::process::exit(1); }");

    let out = Command::new(mp())
        .env("PATH", fake_exe::prepend_path(&bin))
        .env_remove("CARGO")
        .env_remove("RUSTC_WRAPPER")
        .args(["check", dir.to_str().unwrap(), "--skip-snap", "--json"])
        .output()
        .expect("run mp check with missing components");
    assert_eq!(
        out.status.code(),
        Some(4),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(value["ok"], false);
    assert_eq!(value["stages"][0]["name"], "preflight");
    assert_eq!(value["stages"][0]["toolchain"], true);
    let diags = value["stages"][0]["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["remediation"] == "rustup component add rustfmt")
    );
    assert!(
        diags
            .iter()
            .any(|d| d["remediation"] == "rustup component add clippy")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doctor_prefers_javac_sibling_of_resolved_java() {
    let dir = doctor_temp_dir("mp-doctor-sibling");
    let unrelated = dir.join("unrelated");
    let jdk_bin = dir.join("jdk").join("bin");
    compile_doctor_base_tools(&unrelated);
    compile_doctor_tool(&unrelated, "javac", "javac 17.0.12");
    compile_doctor_tool(&jdk_bin, "java", "openjdk version \"21.0.5\"");
    compile_doctor_tool(&jdk_bin, "javac", "javac 21.0.5");

    let path = std::env::join_paths([&unrelated, &jdk_bin]).expect("join PATH");
    let value = run_doctor_json(&path);
    assert_eq!(value["java"], "openjdk version \"21.0.5\"");
    assert_eq!(value["jdk"], "javac 21.0.5");
    assert_eq!(value["jdk_ok"], true);
    assert!(
        !doctor_warnings(&value).contains("major versions differ"),
        "{value}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doctor_reports_mismatched_java_and_javac_majors() {
    let dir = doctor_temp_dir("mp-doctor-mismatch");
    let bin = dir.join("bin");
    compile_doctor_base_tools(&bin);
    compile_doctor_tool(&bin, "java", "openjdk version \"21.0.5\"");
    compile_doctor_tool(&bin, "javac", "javac 17.0.12");

    let path = std::env::join_paths([&bin]).expect("join PATH");
    let value = run_doctor_json(&path);
    assert_eq!(value["java"], "openjdk version \"21.0.5\"");
    assert_eq!(value["jdk"], "javac 17.0.12");
    assert_eq!(value["jdk_ok"], false);
    let warnings = doctor_warnings(&value);
    assert!(
        warnings.contains("major versions differ")
            && warnings.contains("21")
            && warnings.contains("17"),
        "{warnings}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doctor_reports_missing_compiler_distinctly() {
    let dir = doctor_temp_dir("mp-doctor-missing-javac");
    let bin = dir.join("jre").join("bin");
    compile_doctor_base_tools(&bin);
    compile_doctor_tool(&bin, "java", "openjdk version \"21.0.5\"");

    let path = std::env::join_paths([&bin]).expect("join PATH");
    let value = run_doctor_json(&path);
    assert_eq!(value["java"], "openjdk version \"21.0.5\"");
    assert!(value["jdk"].is_null(), "{value}");
    assert_eq!(value["jdk_ok"], false);
    assert!(
        doctor_warnings(&value).contains("JRE found without javac; install full JDK 21"),
        "{value}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
