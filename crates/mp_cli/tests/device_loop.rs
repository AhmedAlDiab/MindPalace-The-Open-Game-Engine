//! Cross-platform mock-`adb` tests for `mp install` and `mp logcat`.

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
    let dir =
        std::env::temp_dir().join(format!("mp-device-loop-{label}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    TempDir(dir)
}

#[test]
fn missing_adb_fails_closed_with_exit_4_toolchain_json() {
    let dir = temp_dir("missing-adb");
    let missing = dir.join("does_not_exist_adb");
    for args in [vec!["install", "--json"], vec!["logcat", "--json"]] {
        let out = Command::new(mp())
            .current_dir(&dir)
            .env("MP_ADB_BIN", &missing)
            .args(&args)
            .output()
            .expect("run mp");
        assert_eq!(out.status.code(), Some(4), "args={args:?}");
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error_class"], "toolchain");
    }
}

#[test]
fn install_and_logcat_json_succeed_and_are_stable_with_mock_adb() {
    let dir = temp_dir("mock-ok");
    let apk = dir.join("app-debug.apk");
    std::fs::write(&apk, b"fake").unwrap();
    std::fs::write(dir.join("mp.toml"), "package = \"com.example.game\"\n").unwrap();

    let adb = fake_exe::compile(
        &dir,
        "mock_adb",
        r#"fn main() {
    let joined = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if joined.contains("devices") {
        print!("List of devices attached\nFAKE123\tdevice\n");
    } else if joined.contains("install -r") {
        println!("Success");
    } else if joined.contains("pidof") {
        println!("4242");
    } else if joined.contains("logcat") {
        print!("I/Test: hello\r\nE/AndroidRuntime: FATAL EXCEPTION: main\r\n");
    } else if joined.contains("monkey") {
        println!("Events injected: 1");
    }
}
"#,
    );

    let install_out = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .args([
            "install",
            "--apk",
            apk.to_str().unwrap(),
            "--launch",
            "--json",
        ])
        .output()
        .expect("run mp install");
    assert!(
        install_out.status.success(),
        "{}",
        String::from_utf8_lossy(&install_out.stderr)
    );
    let iv: serde_json::Value = serde_json::from_slice(&install_out.stdout).expect("install json");
    assert_eq!(iv["ok"], true);
    assert_eq!(iv["command"], "install");
    assert_eq!(iv["serial"], "FAKE123");
    assert_eq!(iv["launched"], true);

    let log_out_1 = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .args(["logcat", "--fatal-only", "--json"])
        .output()
        .expect("run mp logcat 1");
    let log_out_2 = Command::new(mp())
        .current_dir(&dir)
        .env("MP_ADB_BIN", &adb)
        .args(["logcat", "--fatal-only", "--json"])
        .output()
        .expect("run mp logcat 2");
    assert!(log_out_1.status.success());
    assert_eq!(
        log_out_1.stdout, log_out_2.stdout,
        "logcat JSON must be stable"
    );
    let lv: serde_json::Value = serde_json::from_slice(&log_out_1.stdout).expect("logcat json");
    assert_eq!(lv["ok"], true);
    assert_eq!(lv["command"], "logcat");
    assert_eq!(lv["pid"], 4242);
    assert_eq!(lv["fatal_count"], 1);
    let line = lv["lines"][0].as_str().unwrap();
    assert!(!line.contains('\r'), "CRLF must be normalized");
}
