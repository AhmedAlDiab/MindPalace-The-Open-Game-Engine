//! `mp doctor --web`: probe the Rust/wasm toolchain and optional project preflight.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::error::{ErrorClass, Failure, excerpt_from};
use super::project;
use crate::CliError;

pub(crate) fn run(path: Option<&Path>, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    let rustc = crate::command_version("rustc");
    let cargo = crate::command_version("cargo");
    let (wasm_installed, lib_dir) = probe_wasm_target();
    let (bindgen_version, bindgen_error) = match probe_version() {
        Ok(version) => (Some(version), None),
        Err(message) => (None, Some(message)),
    };
    let mut required: Option<String> = None;
    let mut project_is_scripted = false;
    let mut project_value = Value::Null;
    let mut project_failure: Option<Failure> = None;
    if let Some(path) = path {
        match project::preflight(path, None) {
            Ok(plan) => {
                required = Some(plan.required_bindgen.clone());
                project_is_scripted = plan.scripting;
                project_value = json!({
                    "ok": true,
                    "root": plan.root.display().to_string(),
                    "package": plan.package,
                    "scene": plan.scene,
                    "scripting": plan.scripting,
                    "asset_count": plan.assets.len(),
                    "asset_bytes": plan.asset_bytes,
                    "required_wasm_bindgen": plan.required_bindgen,
                });
            }
            Err(failure) => {
                project_value = json!({
                    "ok": false,
                    "path": path.display().to_string(),
                    "error": failure.message,
                    "error_class": failure.class.as_str(),
                });
                project_failure = Some(failure);
            }
        }
    }
    let recommendation = required
        .as_deref()
        .or_else(|| {
            path.is_none()
                .then_some(crate::scaffold::SCAFFOLD_WASM_BINDGEN.trim_start_matches('='))
        })
        .map(super::bindgen::install_hint);
    let install_suffix = recommendation
        .map(|command| format!("; run `{command}`"))
        .unwrap_or_default();
    let matches = match (&required, &bindgen_version) {
        (Some(req), Some(installed)) => Some(req == installed),
        _ => None,
    };
    let mut warnings = Vec::new();
    if rustc.is_none() {
        warnings.push("rustc is not installed".to_owned());
    }
    if cargo.is_none() {
        warnings.push("cargo is not installed".to_owned());
    }
    if !wasm_installed {
        warnings.push("wasm32-unknown-unknown Rust target is not installed".to_owned());
    }
    if let Some(message) = &bindgen_error {
        warnings.push(format!(
            "wasm-bindgen CLI unavailable: {message}{install_suffix}"
        ));
    }
    if let (Some(req), Some(installed)) = (&required, &bindgen_version)
        && req != installed
    {
        warnings.push(format!(
            "wasm-bindgen CLI {installed} does not match required {req}{install_suffix}"
        ));
    }
    let scripting_probe = super::toolchain::probe_wasi_sdk();
    let (wasi_installed, wasi_path, wasi_major, wasi_error) = match &scripting_probe {
        Ok(tc) => (
            true,
            Some(tc.root.display().to_string()),
            tc.major_version,
            None,
        ),
        Err(message) => (false, None, None, Some(message.clone())),
    };
    if let Some(major) = wasi_major
        && major > 34
    {
        warnings.push(format!(
            "detected wasi-sdk major version {major} (> tested 34.0); newer versions may emit unwanted wasi_snapshot_preview1 imports"
        ));
    }
    if project_is_scripted && !wasi_installed {
        warnings.push(format!(
            "wasi-sdk unavailable for scripted web build: {}",
            wasi_error.as_deref().unwrap_or("not found")
        ));
    }
    let mut failure = project_failure;
    if failure.is_none()
        && (rustc.is_none() || cargo.is_none() || !wasm_installed || bindgen_version.is_none())
    {
        let mut missing = Vec::new();
        if rustc.is_none() {
            missing.push("rustc");
        }
        if cargo.is_none() {
            missing.push("cargo");
        }
        if !wasm_installed {
            missing.push("wasm32-unknown-unknown target");
        }
        if bindgen_version.is_none() {
            missing.push("wasm-bindgen CLI");
        }
        failure = Some(Failure::new(
            ErrorClass::Toolchain,
            format!(
                "missing web toolchain prerequisites: {}{}",
                missing.join(", "),
                if bindgen_version.is_none() {
                    install_suffix.clone()
                } else {
                    String::new()
                }
            ),
        ));
    } else if failure.is_none()
        && let (Some(req), Some(installed)) = (&required, &bindgen_version)
        && req != installed
    {
        failure = Some(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen CLI version {installed} does not match required version {req}{install_suffix}"
            ),
        ));
    } else if failure.is_none() && project_is_scripted && !wasi_installed {
        failure = Some(Failure::new(
            ErrorClass::Toolchain,
            format!(
                "missing web scripting toolchain: {}",
                wasi_error.as_deref().unwrap_or("wasi-sdk not found")
            ),
        ));
    }
    let (ok, exit_code) = match &failure {
        Some(failure) => (false, failure.class.exit_code()),
        None => (true, 0),
    };
    let mut report = json!({
        "ok": ok,
        "exit_code": exit_code,
        "command": "doctor",
        "mode": "web",
        "rustc": rustc,
        "cargo": cargo,
        "wasm_target": {
            "triple": "wasm32-unknown-unknown",
            "installed": wasm_installed,
            "lib_dir": lib_dir,
        },
        "wasm_bindgen": {
            "installed": bindgen_version.is_some(),
            "version": bindgen_version,
            "required": required,
            "matches": matches,
        },
        "web_scripting": {
            "required": project_is_scripted,
            "installed": wasi_installed,
            "status": if wasi_installed {
                "ok"
            } else if project_is_scripted {
                "missing"
            } else {
                "optional_missing"
            },
            "wasi_sdk_path": wasi_path,
            "error": wasi_error,
        },
        "project": project_value,
        "warnings": warnings,
    });
    if let Some(failure) = &failure {
        report["error"] = json!(failure.message.as_str());
        report["error_class"] = json!(failure.class.as_str());
        report["hint"] = json!(failure.class.hint());
    }
    if json_output {
        crate::print_json_with(&report, verbose);
    } else {
        print_text(&report);
    }
    Ok(exit_code)
}

fn probe_version() -> Result<String, String> {
    let mut command = Command::new("wasm-bindgen");
    super::toolchain::scrub_host_env(&mut command);
    let output = command
        .arg("--version")
        .output()
        .map_err(|_| "wasm-bindgen CLI is not installed or not on PATH".to_owned())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let excerpt = excerpt_from(&format!("{stderr}\n{stdout}"));
        let detail = excerpt.join("; ");
        return Err(if detail.is_empty() {
            format!(
                "wasm-bindgen --version failed with exit status {}",
                output.status
            )
        } else {
            format!("wasm-bindgen --version failed: {detail}")
        });
    }
    let text = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    let version = text.split_whitespace().last().unwrap_or_default();
    if version.is_empty() {
        Err("could not parse wasm-bindgen --version output".to_owned())
    } else {
        Ok(version.to_owned())
    }
}

fn probe_wasm_target() -> (bool, Option<String>) {
    let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).output() else {
        return (false, None);
    };
    if !output.status.success() {
        return (false, None);
    }
    let sysroot = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if sysroot.is_empty() {
        return (false, None);
    }
    let lib_dir = PathBuf::from(&sysroot)
        .join("lib")
        .join("rustlib")
        .join("wasm32-unknown-unknown")
        .join("lib");
    (lib_dir.is_dir(), Some(lib_dir.display().to_string()))
}

fn string_or_missing(value: &Value) -> &str {
    value.as_str().unwrap_or("NOT FOUND")
}

fn print_text(report: &Value) {
    println!("rustc       {}", string_or_missing(&report["rustc"]));
    println!("cargo       {}", string_or_missing(&report["cargo"]));
    let installed = report["wasm_target"]["installed"]
        .as_bool()
        .unwrap_or(false);
    println!(
        "wasm target wasm32-unknown-unknown ({})",
        if installed {
            "installed"
        } else {
            "NOT INSTALLED"
        }
    );
    if let Some(lib_dir) = report["wasm_target"]["lib_dir"].as_str() {
        println!("wasm lib    {lib_dir}");
    }
    let version = string_or_missing(&report["wasm_bindgen"]["version"]);
    match report["wasm_bindgen"]["required"].as_str() {
        Some(required) => {
            let matches = report["wasm_bindgen"]["matches"]
                .as_bool()
                .map(|matched| matched.to_string())
                .unwrap_or_else(|| "unknown".to_owned());
            println!("wasm-bindgen {version} (required {required}, matches {matches})");
        }
        None => println!("wasm-bindgen {version}"),
    }
    match &report["project"] {
        Value::Null => println!("project     not checked"),
        project if project["ok"].as_bool().unwrap_or(false) => println!(
            "project     ok: {} ({} assets, {} B, requires wasm-bindgen {})",
            project["package"].as_str().unwrap_or("?"),
            project["asset_count"].as_u64().unwrap_or(0),
            project["asset_bytes"].as_u64().unwrap_or(0),
            project["required_wasm_bindgen"].as_str().unwrap_or("?")
        ),
        project => println!(
            "project     ERROR: {}",
            project["error"].as_str().unwrap_or("preflight failed")
        ),
    }
    for warning in report["warnings"].as_array().into_iter().flatten() {
        if let Some(warning) = warning.as_str() {
            println!("warning     {warning}");
        }
    }
    if let Some(error) = report["error"].as_str() {
        println!(
            "status      FAILED ({})",
            report["error_class"].as_str().unwrap_or("error")
        );
        println!("error       {error}");
        if let Some(hint) = report["hint"].as_str() {
            println!("hint        {hint}");
        }
    } else {
        println!("status      ok");
    }
}
