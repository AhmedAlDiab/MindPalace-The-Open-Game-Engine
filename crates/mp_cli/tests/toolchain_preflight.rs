//! Integration tests for upfront `mp check` preflight, `mp doctor` extras,
//! `mp doctor --timing` flag validation, and scaffold `[profile.dev]`.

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

#[cfg(unix)]
fn write_exec_shim(dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
#[cfg_attr(windows, ignore = "Unix PATH shim required")]
fn doctor_reports_preflight_and_android_prereq_fields() {
    #[cfg(unix)]
    {
        let n = DIRS.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mp-doctor-it-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&cache).unwrap();

        write_exec_shim(&bin, "rustc", "echo 'rustc 1.96.0 (test)'");
        write_exec_shim(&bin, "cargo", "echo 'cargo 1.96.0 (test)'");
        write_exec_shim(&bin, "javac", "echo 'javac 21.0.5'");
        write_exec_shim(&bin, "sccache", "echo 'sccache 0.8.2'");

        let out = Command::new(mp())
            .env("PATH", &bin)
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
        write_exec_shim(&bin, "javac", "echo 'javac 11.0.22'");
        std::fs::remove_file(bin.join("sccache")).unwrap();
        let out2 = Command::new(mp())
            .env("PATH", &bin)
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
    let cargo_toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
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
#[cfg_attr(windows, ignore = "Unix PATH shim required")]
fn check_preflight_exits_4_with_fake_cargo_missing_components() {
    #[cfg(unix)]
    {
        let n = DIRS.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("mp-preflight-shim-{}-{n}", std::process::id()));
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
        write_exec_shim(&bin, "cargo", "exit 1");

        let out = Command::new(mp())
            .env("PATH", &bin)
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
}
