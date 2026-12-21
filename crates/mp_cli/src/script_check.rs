//! Stage 1 Luau script gate for `mp check` and optional `luau-analyze` probe.

use std::path::{Path, PathBuf};
use std::process::Command;

use mp_script::{ScriptDiagnostic, check_script_source};
use serde_json::{Value, json};

/// Return `true` if `luau-analyze` is available on `PATH`.
pub(crate) fn luau_analyze_available() -> bool {
    Command::new("luau-analyze")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Run built-in Stage 1 checks across all `scripts/**/*.luau` files under `root`.
///
/// Returns `(ok, stage_json)`. When `luau-analyze` is absent, built-in checks
/// still run and `"luau_analyze": "not_installed"` is reported.
pub(crate) fn run_script_stage(root: &Path, verbose: bool) -> (bool, Value) {
    let scripts_dir = root.join("scripts");
    let mut files = Vec::new();
    collect_luau_files(&scripts_dir, &mut files);
    files.sort();

    let mut diagnostics: Vec<ScriptDiagnostic> = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        match std::fs::read_to_string(file) {
            Ok(source) => {
                diagnostics.extend(check_script_source(&rel, &source));
            }
            Err(error) => diagnostics.push(ScriptDiagnostic {
                file: rel,
                line: 1,
                code: "MP_SCRIPT_IO".to_owned(),
                message: error.to_string(),
            }),
        }
    }

    let analyze_status = if luau_analyze_available() && !files.is_empty() {
        run_luau_analyze(root, &files, &mut diagnostics)
    } else if luau_analyze_available() {
        "ok"
    } else {
        "not_installed"
    };

    let ok = diagnostics.is_empty();
    let shown: Vec<Value> = diagnostics
        .iter()
        .take(if verbose { diagnostics.len() } else { 8 })
        .map(|d| json!({ "file": d.file, "line": d.line, "code": d.code, "message": d.message }))
        .collect();

    let stage = json!({
        "name": "script",
        "ok": ok,
        "files_checked": files.len(),
        "luau_analyze": analyze_status,
        "diagnostic_count": diagnostics.len(),
        "diagnostics": shown,
    });
    (ok, stage)
}

fn collect_luau_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_luau_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "luau") {
            out.push(path);
        }
    }
}

fn run_luau_analyze(
    root: &Path,
    files: &[PathBuf],
    out: &mut Vec<ScriptDiagnostic>,
) -> &'static str {
    let Ok(output) = Command::new("luau-analyze").args(files).output() else {
        return "error";
    };
    if output.status.success() {
        return "ok";
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stdout}\n{stderr}");
    for line in combined.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rel = trimmed
            .strip_prefix(&root.display().to_string())
            .map(|s| s.trim_start_matches(['/', '\\']))
            .unwrap_or(trimmed);
        out.push(ScriptDiagnostic {
            file: rel.to_owned(),
            line: 1,
            code: "MP_SCRIPT_TYPE".to_owned(),
            message: trimmed.to_owned(),
        });
    }
    "diagnostics"
}
