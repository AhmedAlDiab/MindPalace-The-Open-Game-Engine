//! Cross-platform mock-`adb` tests for `mp verify-device`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-verify-device-{label}-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[cfg(unix)]
fn write_mock_adb(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("mock_adb.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write mock adb");
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).unwrap();
    path
}

#[cfg(windows)]
#[allow(dead_code)]
fn write_mock_adb(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("mock_adb.cmd");
    std::fs::write(&path, format!("@echo off\r\n{body}\r\n")).expect("write mock adb");
    path
}

#[test]
fn verify_device_missing_adb_fails_closed_exit_4() {
    let dir = temp_dir("missing-adb");
    let missing = dir.join("does_not_exist_adb");
    let out = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &missing)
        .args(["verify-device", "--package", "com.example.app", "--json"])
        .output()
        .expect("run mp verify-device");
    assert_eq!(out.status.code(), Some(4));
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let v: serde_json::Value = serde_json::from_str(text.trim()).expect("valid JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["exit_code"], 4);
}

#[cfg(unix)]
#[test]
fn verify_device_passes_with_mock_adb_and_lock_cycles() {
    let dir = temp_dir("mock-ok");
    let adb = write_mock_adb(
        &dir,
        r#"case "$*" in
  *"devices"*) printf "List of devices attached\nMOCK1\tdevice\n" ;;
  *"getprop ro.product.cpu.abi"*) echo "arm64-v8a" ;;
  *"pidof"*) echo "9001" ;;
  *"logcat -d"*) printf "I/MindPalace: EngineShim bridge installed\n" ;;
  *) exit 0 ;;
esac"#,
    );
    let out = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .args([
            "verify-device",
            "--package",
            "com.example.app",
            "--wait-seconds",
            "0",
            "--lock-cycles",
            "2",
            "--expect-bridge",
            "--skip-install",
            "--json",
        ])
        .output()
        .expect("run mp verify-device");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let v: serde_json::Value = serde_json::from_str(text.trim()).expect("valid JSON");
    assert_eq!(v["ok"], true);
    assert_eq!(v["command"], "verify-device");
    assert_eq!(v["device_abi"], "arm64-v8a");
    assert_eq!(v["lock_cycles"], 2);
}
