//! Cross-platform mock-`adb` tests for `mp verify-device`.

#[path = "fake_exe/mod.rs"]
mod fake_exe;

use std::path::PathBuf;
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

#[test]
fn verify_device_passes_with_mock_adb_and_lock_cycles() {
    let dir = temp_dir("mock-ok");
    let adb = fake_exe::compile(
        &dir,
        "mock_adb",
        r#"fn main() {
    let joined = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if joined.contains("devices") {
        print!("List of devices attached\nMOCK1\tdevice\n");
    } else if joined.contains("getprop ro.product.cpu.abi") {
        println!("arm64-v8a");
    } else if joined.contains("pidof") {
        println!("9001");
    } else if joined.contains("logcat -d") {
        print!("I/MindPalace: EngineShim bridge installed\n");
    }
}
"#,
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
