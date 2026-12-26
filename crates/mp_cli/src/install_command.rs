//! `mp install` — install an Android APK via `adb` and optionally launch it.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use crate::CliError;
use crate::android_toolchain;

pub struct InstallOptions {
    pub project: PathBuf,
    pub apk: Option<PathBuf>,
    pub serial: Option<String>,
    pub launch: bool,
    pub json: bool,
}

fn strip_verbatim(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("//?/").unwrap_or(&raw).to_owned()
}

fn toolchain_err(msg: impl Into<String>, json_mode: bool) -> CliError {
    let msg = msg.into();
    if json_mode {
        let body = json!({
            "ok": false,
            "command": "install",
            "error_class": "toolchain",
            "error": msg,
        });
        println!("{body}");
    } else {
        eprintln!("error: {msg}");
    }
    CliError::toolchain(msg).reported()
}

pub(crate) fn resolve_package_id(project: &Path) -> Option<String> {
    let manifest_path = project.join("mp.toml");
    let text = std::fs::read_to_string(manifest_path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                let pkg = val.trim().trim_matches('"').trim_matches('\'');
                if !pkg.is_empty() {
                    return Some(pkg.to_owned());
                }
            }
        }
    }
    None
}

fn find_default_apk(project: &Path) -> Option<PathBuf> {
    let apk_root = project.join("android/app/build/outputs/apk");
    let mut found = Vec::new();
    collect_apks(&apk_root, &mut found);
    found.sort();
    found.pop()
}

fn collect_apks(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_apks(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("apk") {
            out.push(path);
        }
    }
}

pub(crate) fn pick_device(adb: &Path, requested: Option<&str>) -> Result<String, String> {
    let out = Command::new(adb)
        .arg("devices")
        .output()
        .map_err(|e| format!("failed to run adb devices: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "adb devices failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let online: Vec<String> = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            (state == "device").then(|| serial.to_owned())
        })
        .collect();
    if let Some(serial) = requested {
        if online.iter().any(|s| s == serial) {
            return Ok(serial.to_owned());
        }
        return Err(format!("requested device '{serial}' is not online"));
    }
    online
        .into_iter()
        .next()
        .ok_or_else(|| "no online Android device found via adb devices".to_owned())
}

pub fn run(opts: InstallOptions) -> Result<u8, CliError> {
    let Some(adb) = android_toolchain::adb() else {
        return Err(toolchain_err(
            "adb not found (install Android platform-tools or set ANDROID_HOME)",
            opts.json,
        ));
    };
    let serial =
        pick_device(&adb, opts.serial.as_deref()).map_err(|msg| toolchain_err(msg, opts.json))?;
    let apk_path = opts
        .apk
        .or_else(|| find_default_apk(&opts.project))
        .ok_or_else(|| {
            toolchain_err(
                "no APK found (pass --apk <FILE> or run `mp build android` first)",
                opts.json,
            )
        })?;
    if !apk_path.is_file() {
        return Err(toolchain_err(
            format!("APK file not found: {}", strip_verbatim(&apk_path)),
            opts.json,
        ));
    }
    let install_out = Command::new(&adb)
        .args(["-s", &serial, "install", "-r"])
        .arg(&apk_path)
        .output()
        .map_err(|e| toolchain_err(format!("failed to execute adb install: {e}"), opts.json))?;
    if !install_out.status.success() {
        return Err(toolchain_err(
            format!(
                "adb install failed: {}",
                String::from_utf8_lossy(&install_out.stderr)
                    .replace("\r\n", "\n")
                    .trim()
            ),
            opts.json,
        ));
    }

    let pkg = resolve_package_id(&opts.project);
    let mut launched = false;
    if opts.launch {
        let Some(ref package_id) = pkg else {
            return Err(toolchain_err(
                "cannot launch: package id not found in mp.toml",
                opts.json,
            ));
        };
        let launch_out = Command::new(&adb)
            .args([
                "-s",
                &serial,
                "shell",
                "monkey",
                "-p",
                package_id,
                "-c",
                "android.intent.category.LAUNCHER",
                "1",
            ])
            .output()
            .map_err(|e| toolchain_err(format!("failed to launch app: {e}"), opts.json))?;
        if !launch_out.status.success() {
            return Err(toolchain_err(
                format!(
                    "app launch failed: {}",
                    String::from_utf8_lossy(&launch_out.stderr)
                        .replace("\r\n", "\n")
                        .trim()
                ),
                opts.json,
            ));
        }
        launched = true;
    }

    if opts.json {
        let body = json!({
            "ok": true,
            "command": "install",
            "serial": serial,
            "apk": strip_verbatim(&apk_path),
            "package": pkg,
            "launched": launched,
        });
        println!("{body}");
    } else {
        println!(
            "installed {} on {serial}{}",
            strip_verbatim(&apk_path),
            if launched { " and launched" } else { "" }
        );
    }
    Ok(0)
}
