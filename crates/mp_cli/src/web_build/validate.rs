//! `mp build web --validate-only <dir>`: offline web bundle manifest validator.

use std::path::{Component, Path};

use serde_json::{Value, json};

use crate::CliError;

const EXIT_INVALID_PATH: u8 = 2;
const EXIT_VALIDATION_FAILED: u8 = 3;
const FORBIDDEN_FLAGS: [&str; 3] = ["ads", "billing", "play_games"];
const EXTERNAL_URL_MARKERS: [&str; 3] = ["http://", "https://", "//"];

/// Validate an existing staged web bundle directory containing `mp_web.json`.
pub(crate) fn run(dir: &Path, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    if !dir.is_dir() {
        return emit_err(
            EXIT_INVALID_PATH,
            dir,
            &[format!(
                "web bundle directory does not exist: {}",
                dir.display()
            )],
            json_output,
            verbose,
        );
    }
    let root = match dir.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            return emit_err(
                EXIT_INVALID_PATH,
                dir,
                &[format!("could not resolve {}: {e}", dir.display())],
                json_output,
                verbose,
            );
        }
    };
    let manifest_path = root.join("mp_web.json");
    let raw = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(e) => {
            return emit_err(
                EXIT_INVALID_PATH,
                dir,
                &[format!("could not read {}: {e}", manifest_path.display())],
                json_output,
                verbose,
            );
        }
    };
    let manifest: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            return emit_err(
                EXIT_VALIDATION_FAILED,
                dir,
                &[format!("invalid mp_web.json: {e}")],
                json_output,
                verbose,
            );
        }
    };

    let mut errors = Vec::new();
    if manifest.get("format").and_then(Value::as_u64) != Some(1) {
        errors.push("mp_web.json: `format` must be 1".to_owned());
    }
    for flag in FORBIDDEN_FLAGS {
        if manifest.get(flag).and_then(Value::as_bool) == Some(true) {
            errors.push(format!(
                "mp_web.json: forbidden mobile flag `{flag}: true` in web bundle"
            ));
        }
    }
    if has_external_url(&raw) {
        errors.push("mp_web.json: contains disallowed external URL".to_owned());
    }
    let mut asset_count = 0usize;
    match manifest.get("assets").and_then(Value::as_array) {
        Some(assets) => {
            asset_count = assets.len();
            for entry in assets {
                match entry.as_str() {
                    Some(rel) => check_asset(&root, rel, &mut errors),
                    None => errors.push("mp_web.json: asset entry must be a string".to_owned()),
                }
            }
        }
        None => errors.push("mp_web.json: missing `assets` array".to_owned()),
    }

    let index_path = root.join("index.html");
    if let Ok(html) = std::fs::read_to_string(&index_path)
        && has_external_url(&html)
    {
        errors.push("index.html: contains disallowed external URL".to_owned());
    }

    if !errors.is_empty() {
        return emit_err(EXIT_VALIDATION_FAILED, dir, &errors, json_output, verbose);
    }

    if json_output {
        crate::print_json_with(
            &json!({
                "ok": true,
                "exit_code": 0,
                "command": "build web --validate-only",
                "bundle_dir": dir.display().to_string(),
                "asset_count": asset_count,
                "errors": [],
            }),
            verbose,
        );
    } else {
        println!("valid web bundle: {} ({asset_count} assets)", dir.display());
    }
    Ok(0)
}

fn check_asset(root: &Path, rel: &str, errors: &mut Vec<String>) {
    let rel_path = Path::new(rel);
    if rel.is_empty()
        || rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        errors.push(format!("asset path escapes bundle root: {rel}"));
        return;
    }
    let full = root.join(rel_path);
    match full.canonicalize() {
        Ok(canon) if canon.starts_with(root) && canon.is_file() => {}
        Ok(canon) if !canon.starts_with(root) => {
            errors.push(format!("asset symlink escapes bundle root: {rel}"));
        }
        _ => {
            errors.push(format!("missing declared asset: {rel}"));
        }
    }
}

fn has_external_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    EXTERNAL_URL_MARKERS.iter().any(|marker| {
        if *marker == "//" {
            // Avoid flagging JS single-line comments or `file://` if not a protocol-relative URL.
            lower.contains("\"//") || lower.contains("'//")
        } else {
            lower.contains(marker)
        }
    })
}

fn emit_err(
    code: u8,
    dir: &Path,
    errors: &[String],
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    if json_output {
        crate::print_json_with(
            &json!({
                "ok": false,
                "exit_code": code,
                "command": "build web --validate-only",
                "bundle_dir": dir.display().to_string(),
                "errors": errors,
            }),
            verbose,
        );
    } else {
        for err in errors {
            eprintln!("mp: {err}");
        }
    }
    Ok(code)
}
