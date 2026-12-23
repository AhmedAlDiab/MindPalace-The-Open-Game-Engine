//! Built-in script checks followed by optional strict analysis of private copies.

mod analyzer;
mod diagnostics;
mod imports;
mod lex;
mod staging;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use mp_script::{ScriptDiagnostic, check_script_source};
use serde_json::{Value, json};

/// Return `true` if `luau-analyze` is available on `PATH`.
pub(crate) fn luau_analyze_available() -> bool {
    Command::new("luau-analyze")
        .arg("--help")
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
    let mut diagnostics = Vec::new();
    if let Err(error) = collect_luau_files(&scripts_dir, &mut files) {
        diagnostics.push(io_error("scripts", error));
    }
    files.sort();

    let mut sources = BTreeMap::new();
    let mut conflicts = false;
    for file in &files {
        let relative = file.strip_prefix(root).expect("discovered under project");
        let Some(name) = relative
            .to_str()
            .filter(|name| !name.contains(['\n', '\r']) && (cfg!(windows) || !name.contains('\\')))
        else {
            diagnostics.push(io_error("scripts", std::io::ErrorKind::InvalidData.into()));
            continue;
        };
        let rel = name.replace('\\', "/");
        match fs::read_to_string(file) {
            Ok(source) => {
                diagnostics.extend(check_script_source(&rel, &source).into_iter().filter(|d| {
                    d.code != "MP_SCRIPT_REQUIRE_ESCAPE" || !imports::escaped_separator(&d.message)
                }));
                match lex::trivia(&source, 0) {
                    Ok(first) => {
                        sources.insert(rel, (source, first));
                    }
                    Err(line) => {
                        conflicts = true;
                        diagnostics.push(ScriptDiagnostic {
                            file: rel,
                            line,
                            code: "MP_SCRIPT_STRICT_CONFLICT".to_owned(),
                            message: "script directives must not disable strict checking"
                                .to_owned(),
                        });
                    }
                }
            }
            Err(error) => diagnostics.push(io_error(&rel, error)),
        }
    }

    let available = luau_analyze_available();
    let analyze_status = if !available {
        "not_installed"
    } else if diagnostics.iter().any(|d| d.code == "MP_SCRIPT_IO") {
        "error"
    } else if conflicts {
        "diagnostics"
    } else if sources.is_empty() {
        "ok"
    } else {
        analyzer::run(&sources, &mut diagnostics)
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

fn io_error(file: &str, error: std::io::Error) -> ScriptDiagnostic {
    ScriptDiagnostic {
        file: file.to_owned(),
        line: 1,
        code: "MP_SCRIPT_IO".to_owned(),
        message: error.to_string(),
    }
}

fn collect_luau_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Ok(()),
        Ok(_) => {}
    };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_luau_files(&path, out)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "luau") {
            out.push(path);
        }
    }
    Ok(())
}
