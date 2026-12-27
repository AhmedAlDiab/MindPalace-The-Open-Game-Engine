//! `mp logcat` — package-filtered Android logcat tail via `adb`.

use std::path::PathBuf;
use std::process::Command;

use serde_json::json;

use crate::CliError;
use crate::android_toolchain;
use crate::install_command::{pick_device, resolve_package_id};

const MAX_JSON_BYTES: usize = 30 * 1024;

pub struct LogcatOptions {
    pub project: PathBuf,
    pub package: Option<String>,
    pub serial: Option<String>,
    pub lines: usize,
    pub fatal_only: bool,
    pub clear: bool,
    pub json: bool,
}

fn toolchain_err(msg: impl Into<String>, json_mode: bool) -> CliError {
    let msg = msg.into();
    if json_mode {
        let body = json!({
            "ok": false,
            "command": "logcat",
            "error_class": "toolchain",
            "error": msg,
        });
        println!("{body}");
    } else {
        eprintln!("error: {msg}");
    }
    CliError::toolchain(msg).reported()
}

fn is_fatal_line(line: &str) -> bool {
    line.contains("FATAL EXCEPTION")
        || line.contains("AndroidRuntime")
        || line.contains(" E ")
        || line.contains(" F ")
        || line.contains("panic")
}

pub fn run(opts: LogcatOptions) -> Result<u8, CliError> {
    let Some(adb) = android_toolchain::adb() else {
        return Err(toolchain_err(
            "adb not found (install Android platform-tools or set ANDROID_HOME)",
            opts.json,
        ));
    };
    let serial =
        pick_device(&adb, opts.serial.as_deref()).map_err(|msg| toolchain_err(msg, opts.json))?;
    let package = opts.package.or_else(|| resolve_package_id(&opts.project));

    if opts.clear {
        let _ = Command::new(&adb)
            .args(["-s", &serial, "logcat", "-c"])
            .output();
    }

    let pid = package.as_deref().and_then(|pkg| {
        let out = Command::new(&adb)
            .args(["-s", &serial, "shell", "pidof", "-s", pkg])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout)
            .replace("\r\n", "\n")
            .trim()
            .to_owned();
        s.parse::<u32>().ok()
    });

    let mut cmd = Command::new(&adb);
    cmd.args(["-s", &serial, "logcat", "-d", "-v", "brief"]);
    if let Some(p) = pid {
        cmd.arg(format!("--pid={p}"));
    }
    if opts.fatal_only {
        cmd.arg("*:E");
    }
    let out = cmd
        .output()
        .map_err(|e| toolchain_err(format!("failed to execute adb logcat: {e}"), opts.json))?;
    if !out.status.success() {
        return Err(toolchain_err(
            format!(
                "adb logcat failed: {}",
                String::from_utf8_lossy(&out.stderr)
                    .replace("\r\n", "\n")
                    .trim()
            ),
            opts.json,
        ));
    }

    let raw = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let mut filtered: Vec<String> = raw
        .lines()
        .filter(|l| !opts.fatal_only || is_fatal_line(l))
        .map(str::to_owned)
        .collect();
    let fatal_count = filtered.iter().filter(|l| is_fatal_line(l)).count();
    let mut truncated = false;
    if filtered.len() > opts.lines {
        let start = filtered.len() - opts.lines;
        filtered = filtered.split_off(start);
        truncated = true;
    }
    let mut total_bytes: usize = filtered.iter().map(|l| l.len() + 3).sum();
    while total_bytes > MAX_JSON_BYTES && !filtered.is_empty() {
        let removed = filtered.remove(0);
        total_bytes = total_bytes.saturating_sub(removed.len() + 3);
        truncated = true;
    }

    if opts.json {
        let body = json!({
            "ok": true,
            "command": "logcat",
            "serial": serial,
            "package": package,
            "pid": pid,
            "lines": filtered,
            "truncated": truncated,
            "fatal_count": fatal_count,
        });
        println!("{body}");
    } else {
        for line in &filtered {
            println!("{line}");
        }
    }
    Ok(0)
}
