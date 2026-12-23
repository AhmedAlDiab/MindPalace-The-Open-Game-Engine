//! Byte offsets for leading trivia and simple literal calls, not a Luau parser.

/// Return the opening delimiter length and end of a long bracket token.
pub(super) fn long_bracket(text: &str) -> Option<(usize, usize)> {
    let rest = text.strip_prefix('[')?;
    let equals = rest.len() - rest.trim_start_matches('=').len();
    if !rest[equals..].starts_with('[') {
        return None;
    }
    let open = equals + 2;
    let close = format!("]{}]", &rest[..equals]);
    let end = text[open..]
        .find(&close)
        .map_or(text.len(), |pos| open + pos + open);
    Some((open, end))
}

/// Consume whitespace and comments. Only actual line comments can set the mode.
pub(super) fn trivia(source: &str, mut at: usize) -> Result<usize, u32> {
    let leading = at == 0;
    loop {
        let rest = source[at..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        at = source.len() - rest.len();
        let Some(comment) = rest.strip_prefix("--") else {
            return Ok(at);
        };
        if let Some((_, end)) = long_bracket(comment) {
            at += 2 + end;
            continue;
        }
        let line = comment.split_once('\n').map_or(comment, |(line, _)| line);
        if leading
            && let Some(mode) = line.strip_prefix('!')
            && matches!(
                mode.split_whitespace().next(),
                Some("nocheck" | "nonstrict")
            )
        {
            return Err(line_number(source, at));
        }
        at += 2 + line.len();
    }
}

pub(super) fn line_number(source: &str, at: usize) -> u32 {
    source[..at].bytes().filter(|&b| b == b'\n').count() as u32 + 1
}

/// Treat interpolated strings as opaque, including nested strings in expressions.
pub(super) fn quoted_end(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut stack = vec![bytes[0]];
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        let top = stack[stack.len() - 1];
        if top == b'}' && b == b'-' && text[i..].starts_with("--") {
            i = trivia(text, i).unwrap_or(text.len());
            continue;
        }
        if top == b'}'
            && b == b'['
            && let Some((_, end)) = long_bracket(&text[i..])
        {
            i += end;
            continue;
        }
        if b == top {
            stack.pop();
            if stack.is_empty() {
                return i + 1;
            }
        } else if b == b'\\' && top != b'}' {
            i += 1;
        } else if b == b'{' && matches!(top, b'`' | b'}') {
            stack.push(b'}');
        } else if top == b'}' && matches!(b, b'\'' | b'"' | b'`') {
            stack.push(b);
        }
        i += 1;
    }
    bytes.len()
}
