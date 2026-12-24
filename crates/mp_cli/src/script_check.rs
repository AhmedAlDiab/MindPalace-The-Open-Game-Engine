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

use mp_script::check_script_source;
use serde_json::{Value, json};

// Only external analysis supplies columns. Keep Stage 1's public type and
// its JSON shape unchanged rather than inventing positions for those errors.
#[derive(Debug, PartialEq, Eq)]
struct ScriptDiagnostic {
    file: String,
    line: u32,
    col: Option<u32>,
    code: String,
    message: String,
}

impl From<mp_script::ScriptDiagnostic> for ScriptDiagnostic {
    fn from(d: mp_script::ScriptDiagnostic) -> Self {
        Self {
            file: d.file,
            line: d.line,
            col: None,
            code: d.code,
            message: d.message,
        }
    }
}

impl ScriptDiagnostic {
    fn to_json(&self) -> Value {
        let mut value = json!({
            "file": self.file, "line": self.line, "code": self.code, "message": self.message,
        });
        if let Some(col) = self.col {
            value["col"] = json!(col);
        }
        value
    }
}

/// Return `true` if `luau-analyze` is available on `PATH`.
pub(crate) fn luau_analyze_available() -> bool {
    probe_luau_analyze().unwrap_or(false)
}

fn probe_luau_analyze() -> std::io::Result<bool> {
    match Command::new("luau-analyze").arg("--help").output() {
        Ok(out) if out.status.success() => Ok(true),
        Ok(_) => Err(std::io::Error::other("luau-analyze --help failed")),
        // A missing interpreter can also produce NotFound for a present tool.
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && !std::env::var_os("PATH").is_some_and(|path| {
                    std::env::split_paths(&path).any(|dir| dir.join("luau-analyze").is_file())
                }) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Run built-in Stage 1 checks across all `scripts/**/*.luau` files under `root`.
///
/// Returns `(ok, stage_json)`. When `luau-analyze` is absent, built-in checks
/// still run and `"luau_analyze": "not_installed"` is reported.
pub(crate) fn run_script_stage(root: &Path, verbose: bool) -> (bool, Value) {
    script_stage_with_probe(root, verbose, probe_luau_analyze())
}

fn script_stage_with_probe(
    root: &Path,
    verbose: bool,
    probe: std::io::Result<bool>,
) -> (bool, Value) {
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
                diagnostics.extend(
                    check_script_source(&rel, &source)
                        .into_iter()
                        .filter(|d| {
                            d.code != "MP_SCRIPT_REQUIRE_ESCAPE"
                                || !imports::escaped_separator(&d.message)
                        })
                        .map(ScriptDiagnostic::from),
                );
                match lex::trivia(&source, 0) {
                    Ok(first) => {
                        sources.insert(rel, (source, first));
                    }
                    Err(line) => {
                        conflicts = true;
                        diagnostics.push(ScriptDiagnostic {
                            file: rel,
                            line,
                            col: None,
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

    let analyze_status = match probe {
        Ok(false) => "not_installed",
        Err(_) => {
            diagnostics.push(diagnostics::failure(
                "scripts",
                "could not launch or probe luau-analyze",
            ));
            "error"
        }
        Ok(true) if diagnostics.iter().any(|d| d.code == "MP_SCRIPT_IO") => "error",
        Ok(true) if conflicts => "diagnostics",
        Ok(true) if sources.is_empty() => "ok",
        Ok(true) => analyzer::run(&sources, &mut diagnostics),
    };

    let ok = diagnostics.is_empty();
    let shown: Vec<Value> = diagnostics
        .iter()
        .take(if verbose { diagnostics.len() } else { 8 })
        .map(ScriptDiagnostic::to_json)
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

#[test]
fn analyzer_probe_spawn_failure_fails_the_stage() {
    let project = staging::Stage::create().unwrap();
    let (ok, stage) = script_stage_with_probe(
        &project.0,
        false,
        Err(std::io::ErrorKind::PermissionDenied.into()),
    );
    assert!(!ok);
    assert_eq!(stage["ok"], false);
    assert_eq!(stage["luau_analyze"], "error");
    assert_eq!(stage["diagnostic_count"], 1);
    assert_eq!(stage["diagnostics"][0]["code"], "MP_SCRIPT_TYPE");
    assert!(
        stage["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("luau-analyze")
    );
}

fn io_error(file: &str, error: std::io::Error) -> ScriptDiagnostic {
    ScriptDiagnostic {
        file: file.to_owned(),
        line: 1,
        col: None,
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
