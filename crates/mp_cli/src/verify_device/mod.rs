//! Cross-OS Android device verifier (`mp verify-device`).

mod back;

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;

use crate::CliError;
use crate::android_toolchain;
use crate::install_command::resolve_package_id;

const FATAL_SIGNATURES: &[&str] = &[
    "FATAL EXCEPTION",
    "AndroidRuntime",
    "Abort message",
    "Fatal signal",
    "SIGSEGV",
    "Rust panic",
    "panicked at",
];

/// Options for `mp verify-device`.
#[derive(Clone, Debug, Default)]
pub struct VerifyDeviceOptions {
    /// Optional project directory used to resolve `package` when `--package` is omitted.
    pub project: Option<PathBuf>,
    /// Optional APK file path to pre-check and install.
    pub apk: Option<PathBuf>,
    /// Optional Android package identifier override.
    pub package: Option<String>,
    /// Activity component name to launch (defaults to `.MainActivity`).
    pub activity: String,
    /// Optional explicit `adb` device serial.
    pub serial: Option<String>,
    /// Seconds to wait after launch before inspecting process state and logcat.
    pub wait_seconds: u64,
    /// Number of power lock/unlock smoke cycles to run.
    pub lock_cycles: u32,
    /// Skip APK installation even when `--apk` is provided.
    pub skip_install: bool,
    /// Require the `EngineShim bridge installed` logcat marker.
    pub expect_bridge: bool,
    /// Press Android Back, verify backgrounding, relaunch, and check lifecycle/surface/frame markers.
    pub test_back: bool,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct DeviceCheck {
    pub(super) name: String,
    pub(super) status: &'static str,
    pub(super) detail: String,
}

pub(super) fn adb_cmd(adb: &PathBuf, serial: &str, args: &[&str]) -> Result<String, CliError> {
    let out = Command::new(adb)
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .map_err(|e| CliError::toolchain(format!("failed to run adb: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
        return Err(CliError::toolchain(format!(
            "adb {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(stdout)
}

fn first_online_serial(adb: &PathBuf, explicit: Option<&str>) -> Result<String, CliError> {
    if let Some(s) = explicit {
        return Ok(s.to_owned());
    }
    let out = Command::new(adb)
        .arg("devices")
        .output()
        .map_err(|e| CliError::toolchain(format!("failed to run adb devices: {e}")))?;
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    for line in text.lines().skip(1) {
        let mut parts = line.split_whitespace();
        if let (Some(serial), Some("device")) = (parts.next(), parts.next()) {
            return Ok(serial.to_owned());
        }
    }
    Err(CliError::toolchain("no online adb device found"))
}

/// Run the cross-OS device verification flow and return `(report_json, exit_code)`.
pub fn run(opts: &VerifyDeviceOptions) -> Result<(serde_json::Value, i32), CliError> {
    let adb = android_toolchain::adb().ok_or_else(|| {
        CliError::toolchain("adb not found; set ANDROID_HOME, PATH, or MP_ADB_BIN")
    })?;
    let serial = first_online_serial(&adb, opts.serial.as_deref())?;
    let project_dir = opts.project.clone().unwrap_or_else(|| PathBuf::from("."));
    let package = match &opts.package {
        Some(p) => p.clone(),
        None => resolve_package_id(&project_dir).ok_or_else(|| {
            CliError::validation("could not resolve Android package id; pass --package")
        })?,
    };
    let activity = if opts.activity.is_empty() {
        ".MainActivity"
    } else {
        opts.activity.as_str()
    };

    let mut checks = Vec::new();
    let mut gate_failed = false;

    let device_abi = adb_cmd(&adb, &serial, &["shell", "getprop", "ro.product.cpu.abi"])?
        .trim()
        .to_owned();
    checks.push(DeviceCheck {
        name: "device_abi".into(),
        status: "pass",
        detail: device_abi.clone(),
    });

    if !opts.skip_install
        && let Some(apk) = &opts.apk
    {
        if !apk.is_file() {
            return Err(CliError::asset(format!("APK not found: {}", apk.display())));
        }
        let apk_bytes =
            std::fs::read(apk).map_err(|e| CliError::asset(format!("read APK failed: {e}")))?;
        if let Ok(entries) = crate::verify_artifacts::zip_scan::parse_central_directory(&apk_bytes)
        {
            let expected_prefix = format!("lib/{device_abi}/");
            let has_abi = entries
                .iter()
                .any(|e| e.name.starts_with(&expected_prefix) && e.name.ends_with(".so"));
            let has_any_lib = entries
                .iter()
                .any(|e| e.name.starts_with("lib/") && e.name.ends_with(".so"));
            if has_any_lib && !has_abi {
                gate_failed = true;
                checks.push(DeviceCheck {
                    name: "abi_match".into(),
                    status: "fail",
                    detail: format!("APK missing {expected_prefix}*.so"),
                });
            }
        }
        let apk_str = apk.to_string_lossy();
        adb_cmd(&adb, &serial, &["install", "-r", "-d", &apk_str])?;
        checks.push(DeviceCheck {
            name: "install".into(),
            status: "pass",
            detail: apk_str.into_owned(),
        });
    }

    let _ = adb_cmd(
        &adb,
        &serial,
        &["shell", "input", "keyevent", "KEYCODE_WAKEUP"],
    );
    let _ = adb_cmd(&adb, &serial, &["logcat", "-c"]);
    let _ = adb_cmd(&adb, &serial, &["shell", "am", "force-stop", &package]);
    let target = format!("{package}/{activity}");
    let _ = adb_cmd(
        &adb,
        &serial,
        &["shell", "am", "start", "-W", "-n", &target],
    );
    if opts.wait_seconds > 0 {
        std::thread::sleep(std::time::Duration::from_secs(opts.wait_seconds));
    }

    let pid_before = adb_cmd(&adb, &serial, &["shell", "pidof", &package])
        .unwrap_or_default()
        .trim()
        .to_owned();
    if pid_before.is_empty() {
        gate_failed = true;
        checks.push(DeviceCheck {
            name: "process_alive".into(),
            status: "fail",
            detail: format!("{package} not running after launch"),
        });
    } else {
        checks.push(DeviceCheck {
            name: "process_alive".into(),
            status: "pass",
            detail: format!("pid={pid_before}"),
        });
    }

    let mut pid_after = pid_before.clone();
    for _ in 0..opts.lock_cycles {
        for key in ["KEYCODE_POWER", "KEYCODE_WAKEUP", "KEYCODE_MENU"] {
            let _ = adb_cmd(&adb, &serial, &["shell", "input", "keyevent", key]);
        }
        pid_after = adb_cmd(&adb, &serial, &["shell", "pidof", &package])
            .unwrap_or_default()
            .trim()
            .to_owned();
        if pid_after.is_empty() || pid_after != pid_before {
            gate_failed = true;
            break;
        }
    }
    if opts.lock_cycles > 0 {
        let ok = !pid_after.is_empty() && pid_after == pid_before;
        let detail = format!(
            "cycles={} before={pid_before} after={pid_after}",
            opts.lock_cycles
        );
        checks.push(DeviceCheck {
            name: "lock_unlock".into(),
            status: if ok { "pass" } else { "fail" },
            detail,
        });
    }

    let pid_flag = format!("--pid={pid_before}");
    let log_args: Vec<&str> = if pid_before.is_empty() {
        vec!["logcat", "-d", "-v", "brief"]
    } else {
        vec!["logcat", "-d", "-v", "brief", &pid_flag]
    };
    let log = adb_cmd(&adb, &serial, &log_args).unwrap_or_default();
    let fatal_hits: Vec<&'static str> = FATAL_SIGNATURES
        .iter()
        .copied()
        .filter(|s| log.contains(s))
        .collect();
    if !fatal_hits.is_empty() {
        gate_failed = true;
    }
    let (fs, fd) = if fatal_hits.is_empty() {
        ("pass", "none".into())
    } else {
        ("fail", fatal_hits.join(", "))
    };
    checks.push(DeviceCheck {
        name: "fatal_logcat".into(),
        status: fs,
        detail: fd,
    });
    if opts.expect_bridge {
        let found = log.contains("EngineShim bridge installed");
        if !found {
            gate_failed = true;
        }
        let (bs, bd) = if found {
            ("pass", "installed")
        } else {
            ("fail", "missing EngineShim bridge installed")
        };
        checks.push(DeviceCheck {
            name: "jni_bridge".into(),
            status: bs,
            detail: bd.into(),
        });
    }
    if opts.test_back {
        back::run_back_check(
            &adb,
            &serial,
            &package,
            activity,
            &pid_before,
            opts.wait_seconds,
            &mut checks,
            &mut gate_failed,
        );
    }

    let exit_code = if gate_failed { 3 } else { 0 };
    let json = serde_json::json!({
        "ok": !gate_failed,
        "command": "verify-device",
        "serial": serial,
        "device_abi": device_abi,
        "package": package,
        "pid_before": pid_before,
        "pid_after": pid_after,
        "lock_cycles": opts.lock_cycles,
        "test_back": opts.test_back,
        "fatal_hits": fatal_hits,
        "checks": checks,
        "exit_code": exit_code,
    });
    Ok((json, exit_code))
}
