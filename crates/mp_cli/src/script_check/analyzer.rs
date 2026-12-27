//! Optional second stage: analyze a complete module tree in one invocation.

use std::collections::BTreeMap;
use std::process::Command;

use super::ScriptDiagnostic;
use super::diagnostics::{failure, parse};
use super::staging::Stage;
use super::{imports, lex};

pub(super) fn run(
    sources: &BTreeMap<String, (String, usize)>,
    diagnostics: &mut Vec<ScriptDiagnostic>,
) -> &'static str {
    let default_target = sources
        .keys()
        .next()
        .map(String::as_str)
        .unwrap_or("scripts");
    let Ok(stage) = Stage::create() else {
        diagnostics.push(failure(
            default_target,
            "could not create private analyzer directory",
        ));
        return "error";
    };
    let mut maps = BTreeMap::new();
    for (file, (source, first)) in sources {
        let copy = match imports::rewrite(file, source, *first, |name| sources.contains_key(name)) {
            Ok(copy) => copy,
            Err((offset, code, message)) => {
                let line = lex::line_number(source, offset);
                if !diagnostics
                    .iter()
                    .any(|d| d.file == *file && d.line == line && d.code == code)
                {
                    diagnostics.push(ScriptDiagnostic {
                        file: file.clone(),
                        line,
                        col: None,
                        code: code.to_owned(),
                        message: message.to_owned(),
                    });
                }
                return "diagnostics";
            }
        };
        let Ok(map) = stage.write(file, &copy, *first) else {
            diagnostics.push(failure(file, "could not stage script for luau-analyze"));
            return "error";
        };
        maps.insert(file.as_str(), map);
    }

    let Ok(output) = Command::new("luau-analyze")
        .current_dir(&stage.0)
        .args(["--mode=strict", "--formatter=gnu"])
        .args(maps.keys())
        .output()
    else {
        diagnostics.push(failure(default_target, "could not launch luau-analyze"));
        return "error";
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let found = parse(&format!("{stdout}\n{stderr}"), &stage.0, &maps);
    if !found.is_empty() {
        diagnostics.extend(found);
        "diagnostics"
    } else if output.status.success() {
        "ok"
    } else {
        diagnostics.push(failure(
            default_target,
            "luau-analyze failed without a recognized error",
        ));
        "error"
    }
}
