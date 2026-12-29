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

struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = std::path::Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<std::path::Path> for TempDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(label: &str) -> TempDir {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-verify-device-{label}-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    TempDir(dir)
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

fn check_status<'a>(v: &'a serde_json::Value, name: &str) -> &'a str {
    v["checks"]
        .as_array()
        .expect("checks array")
        .iter()
        .find(|c| c["name"] == name)
        .and_then(|c| c["status"].as_str())
        .unwrap_or_else(|| panic!("missing check `{name}` in {v}"))
}

#[test]
fn verify_device_test_back_passes_full_lifecycle() {
    let dir = temp_dir("back-ok");
    let state_file = dir.join("state.txt");
    let adb = fake_exe::compile(
        &dir,
        "mock_adb_back_ok",
        r#"fn main() {
    let state_path = std::env::var("MP_MOCK_STATE").unwrap();
    let stage = std::fs::read_to_string(&state_path).unwrap_or_else(|_| "init".into());
    let joined = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if joined.contains("devices") {
        print!("List of devices attached\nMOCK1\tdevice\n");
    } else if joined.contains("getprop ro.product.cpu.abi") {
        println!("arm64-v8a");
    } else if joined.contains("pidof") {
        println!("9001");
    } else if joined.contains("keyevent 4") {
        let _ = std::fs::write(&state_path, "backgrounded");
    } else if joined.contains("am start -W") && stage.trim() == "backgrounded" {
        let _ = std::fs::write(&state_path, "relaunched");
    } else if joined.contains("dumpsys activity activities") {
        if stage.trim() == "backgrounded" {
            println!("topResumedActivity=com.android.launcher/.Launcher");
        } else {
            println!("topResumedActivity=com.example.app/.MainActivity");
        }
    } else if joined.contains("dumpsys window") {
        if stage.trim() == "backgrounded" {
            println!("mCurrentFocus=Window{{launcher}}");
        } else {
            println!("mCurrentFocus=Window{{com.example.app/.MainActivity}}");
        }
    } else if joined.contains("logcat -d") {
        println!("I/MindPalace: back press");
        if stage.trim() == "relaunched" {
            println!("I/MindPalace: surface initialised");
        }
    }
}
"#,
    );
    let out = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .env("MP_MOCK_STATE", &state_file)
        .args([
            "verify-device",
            "--package",
            "com.example.app",
            "--wait-seconds",
            "0",
            "--skip-install",
            "--test-back",
            "--json",
        ])
        .output()
        .expect("run mp verify-device --test-back");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let v: serde_json::Value = serde_json::from_str(text.trim()).expect("valid JSON");
    assert_eq!(v["ok"], true);
    assert_eq!(v["test_back"], true);
    assert_eq!(check_status(&v, "back_process_survived"), "pass");
    assert_eq!(check_status(&v, "back_press_logged"), "pass");
    assert_eq!(check_status(&v, "back_left_foreground"), "pass");
    assert_eq!(check_status(&v, "back_relaunched_foreground"), "pass");
    assert_eq!(check_status(&v, "back_lifecycle_markers"), "pass");
}

#[test]
fn verify_device_test_back_fails_when_stuck_in_foreground() {
    let dir = temp_dir("back-stuck");
    let adb = fake_exe::compile(
        &dir,
        "mock_adb_back_stuck",
        r#"fn main() {
    let joined = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if joined.contains("devices") {
        print!("List of devices attached\nMOCK1\tdevice\n");
    } else if joined.contains("getprop ro.product.cpu.abi") {
        println!("arm64-v8a");
    } else if joined.contains("pidof") {
        println!("9001");
    } else if joined.contains("dumpsys activity activities") {
        println!("topResumedActivity=com.example.app/.MainActivity");
    } else if joined.contains("dumpsys window") {
        println!("mCurrentFocus=Window{{com.example.app/.MainActivity}}");
    } else if joined.contains("logcat -d") {
        println!("I/MindPalace: back press\nI/MindPalace: surface initialised");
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
            "--skip-install",
            "--test-back",
            "--json",
        ])
        .output()
        .expect("run mp verify-device --test-back");
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let v: serde_json::Value = serde_json::from_str(text.trim()).expect("valid JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(check_status(&v, "back_left_foreground"), "fail");
}

#[test]
fn verify_device_test_back_fails_when_lifecycle_markers_missing() {
    let dir = temp_dir("back-nomarker");
    let state_file = dir.join("state.txt");
    let adb = fake_exe::compile(
        &dir,
        "mock_adb_back_nomarker",
        r#"fn main() {
    let state_path = std::env::var("MP_MOCK_STATE").unwrap();
    let stage = std::fs::read_to_string(&state_path).unwrap_or_else(|_| "init".into());
    let joined = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if joined.contains("devices") {
        print!("List of devices attached\nMOCK1\tdevice\n");
    } else if joined.contains("getprop ro.product.cpu.abi") {
        println!("arm64-v8a");
    } else if joined.contains("pidof") {
        println!("9001");
    } else if joined.contains("keyevent 4") {
        let _ = std::fs::write(&state_path, "backgrounded");
    } else if joined.contains("am start -W") && stage.trim() == "backgrounded" {
        let _ = std::fs::write(&state_path, "relaunched");
    } else if joined.contains("dumpsys activity activities") {
        if stage.trim() == "backgrounded" {
            println!("topResumedActivity=com.android.launcher/.Launcher");
        } else {
            println!("topResumedActivity=com.example.app/.MainActivity");
        }
    } else if joined.contains("dumpsys window") {
        println!("mCurrentFocus=Window{{other}}");
    } else if joined.contains("logcat -d") {
        println!("I/MindPalace: back press");
    }
}
"#,
    );
    let out = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .env("MP_MOCK_STATE", &state_file)
        .args([
            "verify-device",
            "--package",
            "com.example.app",
            "--wait-seconds",
            "0",
            "--skip-install",
            "--test-back",
            "--json",
        ])
        .output()
        .expect("run mp verify-device --test-back");
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let v: serde_json::Value = serde_json::from_str(text.trim()).expect("valid JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(check_status(&v, "back_lifecycle_markers"), "fail");
}
