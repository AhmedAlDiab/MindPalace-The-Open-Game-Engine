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

#[test]
fn doctor_reports_preflight_and_android_prereq_fields() {
    let out = Command::new(mp())
        .args(["doctor", "--json"])
        .output()
        .expect("run mp doctor --json");
    assert!(
        out.status.code() == Some(0) || out.status.code() == Some(4),
        "unexpected exit: {:?}",
        out.status.code()
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    for key in [
        "rustfmt",
        "clippy",
        "cargo_ndk",
        "jdk",
        "jdk_ok",
        "sccache",
        "shared_target_dir",
    ] {
        assert!(value.get(key).is_some(), "doctor JSON missing `{key}`");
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

    // Fake `cargo` binary that fails `fmt --version` and `clippy --version`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("fake_bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake_cargo = bin.join("cargo");
        std::fs::write(&fake_cargo, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&fake_cargo, std::fs::Permissions::from_mode(0o755)).unwrap();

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
    }
    #[cfg(not(unix))]
    {
        eprintln!(
            "[SKIP] check_fails_upfront_exit_4_when_rustfmt_or_clippy_missing: unix PATH shim required"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}
