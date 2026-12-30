//! Token stream and call-header helpers over `script_check::lex` for `mp graph`.

use crate::script_check::lex::{long_bracket, quoted_end};

/// One significant Luau token with 1-based `(line, col)` position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tok<'a> {
    pub(super) kind: TokKind<'a>,
    pub(super) line: u32,
    pub(super) col: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TokKind<'a> {
    Ident(&'a str),
    Str(String),
    Punct(&'a str),
}

/// Tokenize LF-normalized Luau source, returning `(tokens, first_error)`.
pub(super) fn tokenize(source: &str) -> (Vec<Tok<'_>>, Option<(u32, String)>) {
    let mut toks = Vec::new();
    let mut err: Option<(u32, String)> = None;
    let bytes = source.as_bytes();
    let (mut i, mut line, mut col) = (0usize, 1u32, 1u32);
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            (i, line, col) = (i + 1, line + 1, 1);
            continue;
        }
        if b.is_ascii_whitespace() {
            (i, col) = (i + 1, col + 1);
            continue;
        }
        let rest = &source[i..];
        if let Some(after) = rest.strip_prefix("--") {
            if let Some((open, end)) = long_bracket(after) {
                if !is_closed_lb(after, open, end) && err.is_none() {
                    err = Some((line, "unterminated long comment".to_owned()));
                }
                advance(&rest[..2 + end], &mut line, &mut col);
                i += 2 + end;
            } else {
                let len = after.find('\n').unwrap_or(after.len());
                (i, col) = (i + 2 + len, col + (2 + len) as u32);
            }
            continue;
        }
        if matches!(b, b'"' | b'\'' | b'`') {
            let end = quoted_end(rest);
            let closed = end >= 2 && rest.as_bytes()[end - 1] == b;
            if !closed && err.is_none() {
                err = Some((line, "unterminated string literal".to_owned()));
            }
            let inner = if closed {
                rest[1..end - 1].replace("\\\\", "\\")
            } else {
                String::new()
            };
            toks.push(Tok {
                kind: TokKind::Str(inner),
                line,
                col,
            });
            advance(&rest[..end], &mut line, &mut col);
            i += end;
            continue;
        }
        if b == b'['
            && let Some((open, end)) = long_bracket(rest)
        {
            let closed = is_closed_lb(rest, open, end);
            if !closed && err.is_none() {
                err = Some((line, "unterminated long string".to_owned()));
            }
            let inner = if closed {
                rest[open..end - open].to_owned()
            } else {
                String::new()
            };
            toks.push(Tok {
                kind: TokKind::Str(inner),
                line,
                col,
            });
            advance(&rest[..end], &mut line, &mut col);
            i += end;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let len = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            toks.push(Tok {
                kind: TokKind::Ident(&rest[..len]),
                line,
                col,
            });
            (i, col) = (i + len, col + len as u32);
            continue;
        }
        if b.is_ascii_digit() {
            let len = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
                .count();
            toks.push(Tok {
                kind: TokKind::Ident(&rest[..len]),
                line,
                col,
            });
            (i, col) = (i + len, col + len as u32);
            continue;
        }
        let two = [
            "+=", "-=", "*=", "/=", "==", "~=", "<=", ">=", "..", "::", "->",
        ];
        let p_len = if two.iter().any(|p| rest.starts_with(p)) {
            2
        } else {
            rest.chars().next().map_or(1, char::len_utf8)
        };
        toks.push(Tok {
            kind: TokKind::Punct(&rest[..p_len]),
            line,
            col,
        });
        advance(&rest[..p_len], &mut line, &mut col);
        i += p_len;
    }
    (toks, err)
}

fn is_closed_lb(text: &str, open: usize, end: usize) -> bool {
    end >= 2 * open && text[..end].ends_with(']') && text.is_char_boundary(end - open)
}

fn advance(slice: &str, line: &mut u32, col: &mut u32) {
    for ch in slice.chars() {
        if ch == '\n' {
            (*line, *col) = (*line + 1, 1);
        } else {
            *col += 1;
        }
    }
}

/// Detect leading `--!strict` / `--!nonstrict` / `--!nocheck` directive.
pub(super) fn leading_mode_directive(source: &str) -> Option<(&'static str, u32)> {
    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("--!") {
            return match rest.split_whitespace().next()? {
                "strict" => Some(("strict", idx as u32 + 1)),
                "nonstrict" => Some(("nonstrict", idx as u32 + 1)),
                "nocheck" => Some(("nocheck", idx as u32 + 1)),
                _ => None,
            };
        }
        if !trimmed.starts_with("--") {
            return None;
        }
    }
    None
}

pub(super) fn parse_fn_name(toks: &[Tok<'_>], mut i: usize) -> (String, usize) {
    let Some(Tok {
        kind: TokKind::Ident(first),
        ..
    }) = toks.get(i)
    else {
        return (String::new(), i);
    };
    let mut name = (*first).to_owned();
    i += 1;
    while let (
        Some(Tok {
            kind: TokKind::Punct(sep @ ("." | ":")),
            ..
        }),
        Some(Tok {
            kind: TokKind::Ident(part),
            ..
        }),
    ) = (toks.get(i), toks.get(i + 1))
    {
        name.push_str(sep);
        name.push_str(part);
        i += 2;
    }
    (name, i)
}

pub(super) fn parse_call(
    toks: &[Tok<'_>],
    i: usize,
    first: &str,
) -> Option<(String, usize, u32, u32)> {
    if i > 0
        && matches!(
            toks[i - 1].kind,
            TokKind::Punct("." | ":") | TokKind::Ident("function")
        )
    {
        return None;
    }
    let mut name = first.to_owned();
    let mut j = i + 1;
    while let (
        Some(Tok {
            kind: TokKind::Punct(sep @ ("." | ":")),
            ..
        }),
        Some(Tok {
            kind: TokKind::Ident(part),
            ..
        }),
    ) = (toks.get(j), toks.get(j + 1))
    {
        name.push_str(sep);
        name.push_str(part);
        j += 2;
    }
    matches!(
        toks.get(j).map(|t| &t.kind),
        Some(TokKind::Punct("(") | TokKind::Str(_))
    )
    .then_some((name, j, toks[i].line, toks[i].col))
}

pub(super) fn first_str_arg(toks: &[Tok<'_>], idx: usize) -> Option<String> {
    match toks.get(idx).map(|t| &t.kind) {
        Some(TokKind::Str(s)) => Some(s.clone()),
        Some(TokKind::Punct("(")) => match toks.get(idx + 1).map(|t| &t.kind) {
            Some(TokKind::Str(s)) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn is_expr_prefix(toks: &[Tok<'_>], i: usize) -> bool {
    if i == 0 {
        return false;
    }
    matches!(
        toks[i - 1].kind,
        TokKind::Punct(
            "=" | "("
                | "["
                | ","
                | "{"
                | "+"
                | "-"
                | "*"
                | "/"
                | "%"
                | "^"
                | ".."
                | "=="
                | "~="
                | "<"
                | "<="
                | ">"
                | ">="
                | "?"
        ) | TokKind::Ident("return" | "and" | "or" | "not" | "elseif" | "else")
    )
}

pub(super) fn in_loop_header(toks: &[Tok<'_>], do_idx: usize) -> bool {
    for j in (0..do_idx).rev() {
        match toks[j].kind {
            TokKind::Ident("for" | "while") => return true,
            TokKind::Ident("end" | "then" | "function" | "repeat" | "until")
            | TokKind::Punct(";") => return false,
            _ => {}
        }
    }
    false
}
