//! Wasm32 Cargo compilation and compiler-artifact selection for web builds.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::error::{ErrorClass, Failure, excerpt_from};
use super::project::ProjectPlan;

/// Effective Cargo build profile selected for `mp build web`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WebBuildProfile {
    Dev,
    Release,
    Web,
}

impl WebBuildProfile {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Release => "release",
            Self::Web => "web",
        }
    }
}

pub(crate) struct CargoArtifact {
    pub(crate) path: PathBuf,
    pub(crate) cargo_wasm_bytes: u64,
}

pub(crate) fn build_wasm(
    plan: &ProjectPlan,
    profile: WebBuildProfile,
    scripting_toolchain: Option<&super::toolchain::WebScriptingToolchain>,
) -> Result<CargoArtifact, Failure> {
    let mut command = Command::new("cargo");
    command
        .current_dir(&plan.root)
        .arg("build")
        .arg("--locked")
        .arg("--target")
        .arg("wasm32-unknown-unknown")
        .arg("--lib")
        .arg("--message-format=json-render-diagnostics")
        .arg("--package")
        .arg(&plan.package);
    super::toolchain::scrub_host_env(&mut command);
    if let Some(toolchain) = scripting_toolchain {
        toolchain.apply_env(&mut command);
    }
    match profile {
        WebBuildProfile::Dev => {}
        WebBuildProfile::Release => {
            command.arg("--release");
        }
        WebBuildProfile::Web => {
            command.args(["--profile", "web"]);
        }
    }
    let output = command.output().map_err(|error| {
        Failure::new(
            ErrorClass::Toolchain,
            format!("could not launch cargo for wasm32-unknown-unknown: {error}"),
        )
    })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let log = cargo_failure_log(&stdout, &stderr);
        return Err(Failure::new(
            ErrorClass::Cargo,
            format!(
                "cargo build failed for package `{}` ({})",
                plan.package,
                crate::process_diag::failure_context(output.status)
            ),
        )
        .with_excerpt(extract_rustc_excerpt(&log)));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let artifact = select_artifact(plan, &stdout)?;
    const DEV_WASM_WARN_BYTES: u64 = 15 * 1024 * 1024;
    if profile == WebBuildProfile::Dev && artifact.cargo_wasm_bytes > DEV_WASM_WARN_BYTES {
        eprintln!(
            "mp: warning: dev wasm artifact is {:.1} MiB (> 15 MiB); consider --release or --profile web",
            artifact.cargo_wasm_bytes as f64 / (1024.0 * 1024.0)
        );
    }
    Ok(artifact)
}

fn cargo_failure_log(stdout: &str, stderr: &str) -> String {
    let mut log = String::new();
    for line in stdout.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let message = &value["message"];
        if let Some(rendered) = message.get("rendered").and_then(Value::as_str)
            && !rendered.trim().is_empty()
        {
            log.push_str(rendered);
            if !rendered.ends_with('\n') {
                log.push('\n');
            }
        } else if let Some(text) = message.get("message").and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            log.push_str(text);
            log.push('\n');
        }
    }
    log.push_str(stderr);
    log
}

fn select_artifact(plan: &ProjectPlan, stdout: &str) -> Result<CargoArtifact, Failure> {
    let manifest = &plan.manifest_path;
    let expected_manifest = fs::canonicalize(manifest).map_err(|error| {
        Failure::new(
            ErrorClass::Artifact,
            format!("could not resolve {}: {error}", manifest.display()),
        )
    })?;
    let mut matches = Vec::new();
    for line in stdout.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-artifact") {
            continue;
        }
        let Some(manifest_path) = value.get("manifest_path").and_then(Value::as_str) else {
            continue;
        };
        let raw_manifest = Path::new(manifest_path);
        let resolved_manifest = if raw_manifest.is_absolute() {
            raw_manifest.to_path_buf()
        } else {
            plan.root.join(raw_manifest)
        };
        if fs::canonicalize(&resolved_manifest).ok().as_deref() != Some(expected_manifest.as_path())
        {
            continue;
        }
        let target = &value["target"];
        let has_cdylib = |key: &str| {
            target
                .get(key)
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(|item| item.as_str() == Some("cdylib")))
        };
        if has_cdylib("crate_types") || has_cdylib("kind") {
            matches.push(value);
        }
    }
    if matches.len() != 1 {
        return Err(Failure::new(
            ErrorClass::Artifact,
            format!(
                "expected exactly one cdylib wasm artifact for {}, found {}",
                manifest.display(),
                matches.len()
            ),
        ));
    }
    let artifact = &matches[0];
    let filenames = artifact.get("filenames").and_then(Value::as_array);
    let filename = filenames.and_then(|files| {
        let wasm_files: Vec<&str> = files
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| Path::new(name).extension().and_then(|e| e.to_str()) == Some("wasm"))
            .collect();
        if wasm_files.len() == 1 {
            return Some(wasm_files[0]);
        }
        let expected = format!("{}.wasm", plan.out_name);
        let exact: Vec<&str> = wasm_files
            .into_iter()
            .filter(|name| Path::new(name).file_name().and_then(|f| f.to_str()) == Some(&expected))
            .collect();
        (exact.len() == 1).then(|| exact[0])
    });
    let Some(filename) = filename else {
        return Err(Failure::new(
            ErrorClass::Artifact,
            "cargo artifact must list exactly one wasm filename",
        ));
    };
    let raw_path = Path::new(filename);
    let path = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        plan.root.join(raw_path)
    };
    let meta = fs::symlink_metadata(&path).map_err(|error| {
        Failure::new(
            ErrorClass::Artifact,
            format!("cargo wasm artifact {} is missing: {error}", path.display()),
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Failure::new(
            ErrorClass::Artifact,
            format!(
                "cargo wasm artifact {} is not a regular file",
                path.display()
            ),
        ));
    }
    if meta.len() < 4 {
        return Err(Failure::new(
            ErrorClass::Artifact,
            format!(
                "cargo wasm artifact {} is too small to be WebAssembly",
                path.display()
            ),
        ));
    }
    let mut file = fs::File::open(&path).map_err(|error| {
        Failure::new(
            ErrorClass::Artifact,
            format!(
                "could not open cargo wasm artifact {}: {error}",
                path.display()
            ),
        )
    })?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).map_err(|error| {
        Failure::new(
            ErrorClass::Artifact,
            format!(
                "could not read cargo wasm artifact {}: {error}",
                path.display()
            ),
        )
    })?;
    if &magic != b"\0asm" {
        return Err(Failure::new(
            ErrorClass::Artifact,
            format!(
                "cargo wasm artifact {} does not start with the WebAssembly magic header",
                path.display()
            ),
        ));
    }
    let canonical = fs::canonicalize(&path).map_err(|error| {
        Failure::new(
            ErrorClass::Artifact,
            format!(
                "could not canonicalize cargo wasm artifact {}: {error}",
                path.display()
            ),
        )
    })?;
    Ok(CargoArtifact {
        path: canonical,
        cargo_wasm_bytes: meta.len(),
    })
}

/// Extract the first complete rustc compiler error block (up to 20 lines / 2 KiB),
/// skipping summary-only `error: could not compile ...` lines. Falls back to
/// `excerpt_from(log)` when no structured error block is present.
pub(crate) fn extract_rustc_excerpt(log: &str) -> Vec<String> {
    let is_summary = |s: &str| {
        s.starts_with("error: could not compile ")
            || s.starts_with("error: aborting due to ")
            || s.starts_with("error: build failed")
    };
    let lines: Vec<String> = log.lines().map(crate::build_log::sanitize_line).collect();
    let start = lines.iter().position(|line| {
        let trimmed = line.trim_start();
        (trimmed.starts_with("error[") || trimmed.starts_with("error:")) && !is_summary(trimmed)
    });
    let Some(start) = start else {
        return excerpt_from(log);
    };
    let mut out = Vec::new();
    let mut total_bytes = 0usize;
    for (idx, line) in lines[start..].iter().enumerate() {
        let trimmed_end = line.trim_end();
        let trimmed_start = trimmed_end.trim_start();
        if idx > 0
            && (trimmed_start.starts_with("error[")
                || trimmed_start.starts_with("error:")
                || trimmed_start.starts_with("warning:")
                || trimmed_start.starts_with("For more information about this error"))
        {
            break;
        }
        if idx > 0 && trimmed_end.is_empty() {
            if !out.is_empty() {
                break;
            }
            continue;
        }
        let clipped: String = trimmed_end.chars().take(300).collect();
        let next_bytes = total_bytes + clipped.len() + 1;
        if out.len() >= 20 || (next_bytes > 2048 && !out.is_empty()) {
            break;
        }
        total_bytes = next_bytes;
        out.push(clipped);
    }
    if out.is_empty() {
        excerpt_from(log)
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_rustc_excerpt_surfaces_real_error_block_before_summary() {
        let stderr = r#"   Compiling my_game v0.1.0 (/tmp/my_game)
error[E0433]: failed to resolve: use of undeclared type `Foo`
  --> src/lib.rs:12:9
   |
12 |     let x = Foo::new();
   |             ^^^ use of undeclared type `Foo`
   |
   = help: consider importing this struct

For more information about this error, try `rustc --explain E0433`.
error: could not compile `my_game` (lib) due to 1 previous error
"#;
        let excerpt = extract_rustc_excerpt(stderr);
        assert!(!excerpt.is_empty());
        assert!(excerpt[0].contains("error[E0433]"), "{excerpt:?}");
        assert!(
            excerpt.iter().any(|l| l.contains("--> src/lib.rs:12:9")),
            "{excerpt:?}"
        );
        assert!(
            excerpt.iter().any(|l| l.contains("Foo::new()")),
            "{excerpt:?}"
        );
        assert!(
            !excerpt.iter().any(|l| l.contains("could not compile")),
            "summary line should not crowd out root cause: {excerpt:?}"
        );
    }
}
