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
    /// File.
    pub file: String,
    /// Line.
    pub line: u32,
    /// Code.
    pub code: String,
    /// Message.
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
    let sanitized = sanitize(source);
    for (idx, raw_line) in sanitized.code.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line_no = (idx + 1) as u32;
        if !line.trim().is_empty() {
            for &(needle, hint) in BANNED_APIS {
                if let Some(pos) = line.find(needle)
                    && is_word_boundary_before(line, pos)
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
        }
    }
    for (offset, req) in extract_require_literals(&sanitized.code, &sanitized.literals) {
        if let Err(err) = validate_require_path(req) {
            out.push(ScriptDiagnostic {
                file: file.to_owned(),
                line: line_number_at(source, offset),
                code: "MP_SCRIPT_REQUIRE_ESCAPE".to_owned(),
                message: err.to_string(),
            });
        }
    }
}

fn line_number_at(source: &str, offset: usize) -> u32 {
    source.as_bytes()[..offset]
        .iter()
        .filter(|&&b| b == b'\n')
        .count() as u32
        + 1
}

fn check_syntax(file: &str, source: &str, out: &mut Vec<ScriptDiagnostic>) {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    crate::wasm_shim::init_cpp_runtime();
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

struct StringLiteral {
    start: usize,
    content: String,
}

struct Sanitized {
    code: String,
    literals: Vec<StringLiteral>,
}

fn sanitize(source: &str) -> Sanitized {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = scan_comment(bytes, i, &mut out);
            continue;
        }
        if let Some((level, content_start)) = long_bracket_open(bytes, i) {
            i = scan_long_literal(
                source,
                bytes,
                i,
                level,
                content_start,
                &mut out,
                &mut literals,
            );
            continue;
        }
        if b == b'"' || b == b'\'' {
            i = scan_quoted(source, bytes, i, &mut out, &mut literals);
            continue;
        }
        if b == b'`' {
            i = scan_backtick(source, bytes, i, &mut out, &mut literals);
            continue;
        }
        i += 1;
    }
    Sanitized {
        code: String::from_utf8(out).unwrap_or_default(),
        literals,
    }
}

fn scan_comment(bytes: &[u8], start: usize, out: &mut [u8]) -> usize {
    if let Some((level, content_start)) = long_bracket_open(bytes, start + 2) {
        let end =
            long_bracket_close(bytes, content_start, level).map_or(bytes.len(), |(_, end)| end);
        blank(&mut out[start..end]);
        return end;
    }
    let mut end = start + 2;
    while end < bytes.len() && bytes[end] != b'\n' {
        end += 1;
    }
    blank(&mut out[start..end]);
    end
}

fn scan_long_literal(
    source: &str,
    bytes: &[u8],
    start: usize,
    level: usize,
    content_start: usize,
    out: &mut [u8],
    literals: &mut Vec<StringLiteral>,
) -> usize {
    let (content_end, end) =
        long_bracket_close(bytes, content_start, level).unwrap_or((bytes.len(), bytes.len()));
    literals.push(StringLiteral {
        start,
        content: source[content_start..content_end].to_owned(),
    });
    blank(&mut out[start..end]);
    end
}

fn scan_quoted(
    source: &str,
    bytes: &[u8],
    start: usize,
    out: &mut [u8],
    literals: &mut Vec<StringLiteral>,
) -> usize {
    let quote = bytes[start];
    let mut j = start + 1;
    let mut content_end = None;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                j += 1;
                if j < bytes.len() {
                    j += 1;
                }
            }
            c if c == quote => {
                content_end = Some(j);
                j += 1;
                break;
            }
            _ => j += 1,
        }
    }
    let end = j;
    let content_end = content_end.unwrap_or(end);
    literals.push(StringLiteral {
        start,
        content: source[start + 1..content_end].to_owned(),
    });
    blank(&mut out[start..end]);
    end
}

fn scan_backtick(
    source: &str,
    bytes: &[u8],
    start: usize,
    out: &mut [u8],
    literals: &mut Vec<StringLiteral>,
) -> usize {
    let len = bytes.len();
    let mut segment_start = start;
    let mut i = start + 1;
    while i < len {
        match bytes[i] {
            b'\\' => {
                i += 1;
                if i < len {
                    i += 1;
                }
            }
            b'`' => {
                blank(&mut out[segment_start..i + 1]);
                return i + 1;
            }
            b'{' => {
                blank(&mut out[segment_start..i]);
                let after = scan_interpolation(source, bytes, i + 1, out, literals);
                segment_start = after;
                i = after;
            }
            _ => i += 1,
        }
    }
    blank(&mut out[segment_start..len]);
    len
}

fn scan_interpolation(
    source: &str,
    bytes: &[u8],
    start: usize,
    out: &mut [u8],
    literals: &mut Vec<StringLiteral>,
) -> usize {
    let len = bytes.len();
    let mut depth = 1usize;
    let mut i = start;
    while i < len {
        let b = bytes[i];
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = scan_comment(bytes, i, out);
            continue;
        }
        if let Some((level, content_start)) = long_bracket_open(bytes, i) {
            i = scan_long_literal(source, bytes, i, level, content_start, out, literals);
            continue;
        }
        match b {
            b'"' | b'\'' => i = scan_quoted(source, bytes, i, out, literals),
            b'`' => i = scan_backtick(source, bytes, i, out, literals),
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => i += 1,
        }
    }
    len
}

fn long_bracket_open(bytes: &[u8], pos: usize) -> Option<(usize, usize)> {
    if bytes.get(pos) != Some(&b'[') {
        return None;
    }
    let mut j = pos + 1;
    while bytes.get(j) == Some(&b'=') {
        j += 1;
    }
    (bytes.get(j) == Some(&b'[')).then_some((j - pos - 1, j + 1))
}

fn long_bracket_close(bytes: &[u8], start: usize, level: usize) -> Option<(usize, usize)> {
    for j in start..bytes.len() {
        if bytes[j] != b']' {
            continue;
        }
        let close = j.checked_add(1).and_then(|n| n.checked_add(level))?;

        if close < bytes.len()
            && bytes[close] == b']'
            && bytes[j + 1..close].iter().all(|&b| b == b'=')
        {
            return Some((j, close + 1));
        }
    }
    None
}

fn blank(slice: &mut [u8]) {
    for byte in slice {
        if *byte != b'\n' && *byte != b'\r' {
            *byte = b' ';
        }
    }
}

fn is_word_boundary_before(text: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let prev = text[..pos].chars().next_back().unwrap_or(' ');
    !prev.is_ascii_alphanumeric() && prev != '_' && prev != '.'
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn extract_require_literals<'a>(
    sanitized: &str,
    literals: &'a [StringLiteral],
) -> Vec<(usize, &'a str)> {
    let bytes = sanitized.as_bytes();
    let mut out = Vec::new();
    let mut offset = 0usize;
    while let Some(rel) = sanitized[offset..].find("require") {
        let idx = offset + rel;
        let after = idx + "require".len();
        if is_word_boundary_before(sanitized, idx)
            && (after >= bytes.len() || !is_identifier_byte(bytes[after]))
        {
            let mut pos = after;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && bytes[pos] == b'(' {
                let paren_end = pos + 1;
                let literal = literals
                    .iter()
                    .filter(|lit| {
                        lit.start >= paren_end
                            && bytes[paren_end..lit.start]
                                .iter()
                                .all(|b| b.is_ascii_whitespace())
                    })
                    .min_by_key(|lit| lit.start);
                if let Some(literal) = literal {
                    out.push((literal.start, literal.content.as_str()));
                }
            }
        }
        offset = after;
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
