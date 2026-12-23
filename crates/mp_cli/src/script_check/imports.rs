//! Translate script-root imports to Luau CLI module paths on analyzer copies only.

use mp_script::sandbox::validate_require_path;

use super::lex::{long_bracket, quoted_end, trivia};

/// Stage 1 sees raw source, so an escaped backslash looks like an empty segment.
/// Keep all other diagnostics, including escapes that decode to unsafe paths.
pub(super) fn escaped_separator(message: &str) -> bool {
    let Some((_, path)) = message.split_once("require path '") else {
        return false;
    };
    let Some(raw) = path.strip_suffix("' must be a safe relative path") else {
        return false;
    };
    raw.contains("\\\\") && validate_require_path(&raw.replace("\\\\", "\\")).is_ok()
}

fn relative(importer: &str, target: &str) -> String {
    let mut from = importer.split('/').skip(1).collect::<Vec<_>>();
    from.pop();
    let to = target.split('/').collect::<Vec<_>>();
    let common = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let prefix = if common == from.len() {
        "./".to_owned()
    } else {
        "../".repeat(from.len() - common)
    };
    format!("{prefix}{}", to[common..].join("/"))
}

fn skip(source: &str, at: usize) -> usize {
    trivia(source, at).unwrap_or(source.len())
}

/// Match a single quoted or long-bracket literal, not an expression prefix.
fn literal(source: &str, after: usize) -> Option<(usize, usize, String)> {
    let mut start = skip(source, after);
    let parens = source[start..].starts_with('(');
    if parens {
        start = skip(source, start + 1);
    }
    let text = &source[start..];
    let (end, raw) = if text.starts_with(['\'', '"']) {
        let end = quoted_end(text);
        if end < 2 || text.as_bytes()[end - 1] != text.as_bytes()[0] {
            return None;
        }
        (end, text[1..end - 1].replace("\\\\", "\\"))
    } else {
        let (open, end) = long_bracket(text)?;
        if end < 2 * open || !text[..end].ends_with(']') || !text.is_char_boundary(end - open) {
            return None;
        }
        (end, text[open..end - open].to_owned())
    };
    let end = start + end;
    if raw.contains(['\n', '\r']) || (parens && !source[skip(source, end)..].starts_with(')')) {
        return None;
    }
    Some((start, end, raw))
}

pub(super) fn rewrite(
    file: &str,
    source: &str,
    first: usize,
    exists: impl Fn(&str) -> bool,
) -> Result<String, (usize, &'static str, &'static str)> {
    let mut result = String::new();
    let mut copied = 0;
    let mut at = first;
    let mut member = false;
    while at < source.len() {
        let text = &source[at..];
        let b = text.as_bytes()[0];
        if b.is_ascii_alphanumeric() || b == b'_' {
            let len = text
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            at += len;
            if !member
                && &text[..len] == "require"
                && let Some((start, end, raw)) = literal(source, at)
            {
                let target = validate_require_path(&raw).map_err(|_| {
                    (
                        start,
                        "MP_SCRIPT_REQUIRE_ESCAPE",
                        "require path must be a safe relative path",
                    )
                })?;
                let target = target
                    .split('/')
                    .filter(|s| *s != ".")
                    .collect::<Vec<_>>()
                    .join("/");
                let module = target.strip_suffix(".luau").expect("validated Luau path");
                if matches!(module.rsplit('/').next(), Some("" | "." | ".."))
                    || !exists(&format!("scripts/{target}"))
                {
                    return Err((
                        start,
                        "MP_SCRIPT_TYPE",
                        "Unknown require: module not found under scripts",
                    ));
                }
                let path = relative(file, module);
                result.push_str(&source[copied..start]);
                result.push('"');
                result.push_str(&path.replace('"', "\\\""));
                result.push('"');
                copied = end;
                at = end;
            }
        } else if matches!(b, b'\'' | b'"' | b'`') {
            at += quoted_end(text);
        } else if let Some((_, end)) = long_bracket(text) {
            at += end;
        } else {
            at += text.chars().next().unwrap().len_utf8();
        }
        member = matches!(b, b'.' | b':');
        at = skip(source, at);
    }
    result.push_str(&source[copied..]);
    Ok(result)
}
