//! Stage 1 Luau `--!strict` header, purity, `require`, and syntax checker.
//!
//! Runs with zero external binaries using the embedded Luau compiler.

use mlua::Lua;
use serde::{Deserialize, Serialize};

use crate::parse_error_line;
use crate::sandbox::validate_require_path;

/// One structured diagnostic emitted by [`check_script_source`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptDiagnostic {
    pub file: String,
    pub line: u32,
    pub code: String,
    pub message: String,
}

const BANNED_APIS: &[(&str, &str)] = &[
    ("math.randomseed", "use mp.rng() with deterministic seed"),
    ("math.random", "use mp.rng() / mp.rng_range() instead"),
    ("os.clock", "use mp.tick() / mp.dt() instead"),
    ("os.time", "use mp.utc_secs() instead"),
    ("os.date", "use deterministic host calendar instead"),
    ("io.", "filesystem I/O is disabled in sandbox"),
    ("debug.", "debug library is disabled in sandbox"),
    ("loadfile", "dynamic file loading is disabled in sandbox"),
    ("dofile", "dynamic file loading is disabled in sandbox"),
];

/// Validate a Luau script source without executing it.
pub fn check_script_source(file: &str, source: &str) -> Vec<ScriptDiagnostic> {
    let mut diagnostics = Vec::new();
    check_strict_header(file, source, &mut diagnostics);
    check_purity_and_requires(file, source, &mut diagnostics);
    check_syntax(file, source, &mut diagnostics);
    diagnostics
}

fn check_strict_header(file: &str, source: &str, out: &mut Vec<ScriptDiagnostic>) {
    let first = source
        .lines()
        .enumerate()
        .find(|(_, line)| !line.trim().is_empty());
    match first {
        Some((_, line)) if line.trim() == "--!strict" => {}
        Some((idx, _)) => out.push(ScriptDiagnostic {
            file: file.to_owned(),
            line: (idx + 1) as u32,
            code: "MP_SCRIPT_STRICT_MISSING".to_owned(),
            message: "first non-empty line must be '--!strict'".to_owned(),
        }),
        None => out.push(ScriptDiagnostic {
            file: file.to_owned(),
            line: 1,
            code: "MP_SCRIPT_STRICT_MISSING".to_owned(),
            message: "script is empty; expected '--!strict' header".to_owned(),
        }),
    }
}

fn check_purity_and_requires(file: &str, source: &str, out: &mut Vec<ScriptDiagnostic>) {
    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let code = strip_line_comment(raw_line);
        if code.trim().is_empty() {
            continue;
        }
        for (needle, hint) in BANNED_APIS {
            if let Some(pos) = code.find(needle)
                && is_word_boundary_before(code, pos)
            {
                out.push(ScriptDiagnostic {
                    file: file.to_owned(),
                    line: line_no,
                    code: "MP_SCRIPT_PURITY".to_owned(),
                    message: format!("forbidden API '{needle}': {hint}"),
                });
                break;
            }
        }
        for req in extract_require_literals(code) {
            if let Err(err) = validate_require_path(req) {
                out.push(ScriptDiagnostic {
                    file: file.to_owned(),
                    line: line_no,
                    code: "MP_SCRIPT_REQUIRE_ESCAPE".to_owned(),
                    message: err.to_string(),
                });
            }
        }
    }
}

fn check_syntax(file: &str, source: &str, out: &mut Vec<ScriptDiagnostic>) {
    let lua = Lua::new();
    if let Err(err) = lua.load(source).set_name(file).into_function() {
        let msg = err.to_string();
        let line = parse_error_line(&msg).unwrap_or(1);
        out.push(ScriptDiagnostic {
            file: file.to_owned(),
            line,
            code: "MP_SCRIPT_SYNTAX".to_owned(),
            message: msg,
        });
    }
}

fn strip_line_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    for (i, ch) in line.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            continue;
        }
        if ch == '-' && bytes.get(i + 1) == Some(&b'-') {
            return &line[..i];
        }
    }
    line
}

fn is_word_boundary_before(text: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let prev = text[..pos].chars().next_back().unwrap_or(' ');
    !prev.is_ascii_alphanumeric() && prev != '_' && prev != '.'
}

fn extract_require_literals(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(idx) = rest.find("require") {
        let after = rest[idx + "require".len()..].trim_start();
        if let Some(inner) = after.strip_prefix('(') {
            let inner = inner.trim_start();
            if let Some(q) = inner.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let tail = &inner[q.len_utf8()..];
                if let Some(end) = tail.find(q) {
                    out.push(&tail[..end]);
                    rest = &tail[end + q.len_utf8()..];
                    continue;
                }
            }
        }
        rest = &rest[idx + "require".len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_strict_script_produces_zero_diagnostics() {
        let src = "--!strict\n-- math.random() in comment is fine\nlocal M = {}\nfunction M.on_tick(state: any, dt: number)\n    state.x = mp.rng() + dt\nend\nreturn M\n";
        assert!(check_script_source("ok.luau", src).is_empty());
    }

    #[test]
    fn catches_missing_strict_header() {
        let diags = check_script_source("no_strict.luau", "local x = 1\nreturn {}\n");
        assert!(diags.iter().any(|d| d.code == "MP_SCRIPT_STRICT_MISSING"));
    }

    #[test]
    fn catches_banned_apis_and_escaping_require() {
        let src = "--!strict\nlocal r = math.random()\nlocal t = os.clock()\nlocal s = require(\"../secret\")\nreturn { r, t, s }\n";
        let diags = check_script_source("bad.luau", src);
        assert_eq!(
            diags
                .iter()
                .filter(|d| d.code == "MP_SCRIPT_PURITY")
                .count(),
            2
        );
        assert!(diags.iter().any(|d| d.code == "MP_SCRIPT_REQUIRE_ESCAPE"));
    }

    #[test]
    fn catches_syntax_error_with_line_number() {
        let src = "--!strict\nlocal M = {}\nfunction broken(\nreturn M\n";
        let diags = check_script_source("syntax.luau", src);
        let syn = diags
            .iter()
            .find(|d| d.code == "MP_SCRIPT_SYNTAX")
            .expect("syntax error");
        assert!(syn.line >= 3, "expected line >= 3, got {}", syn.line);
    }
}
