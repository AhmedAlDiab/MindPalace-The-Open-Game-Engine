//! Shared bounded token recognition for bindgen glue and leaf modules.
use std::ops::Range;

use super::{INVALID, MAX_SINGLE_FILE_BYTES};

const LOCAL_EXPORTS: &[&str] = &[
    "class", "function", "const", "let", "var", "default", "async",
];
const OPERANDS: &str = "return throw case typeof void delete yield await in instanceof";
const AMBIGUOUS: &str = concat!(
    "break continue debugger do else if for while with switch catch try finally ",
    "function class extends const let var export import default new of super enum ",
    "implements interface package private protected public static"
);

fn identifier(token: &str) -> bool {
    let mut bytes = token.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b"_$".contains(&b))
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b))
}
fn named(lex: &mut Lex<'_>) -> Result<(), String> {
    let mut token = lex.token()?;
    while token != "}" {
        if !identifier(token) {
            return Err(INVALID.into());
        }
        token = lex.token()?;
        if token == "as" {
            if !identifier(lex.token()?) {
                return Err(INVALID.into());
            }
            token = lex.token()?;
        }
        if token != "," && token != "}" {
            return Err(INVALID.into());
        }
        if token == "," {
            token = lex.token()?;
        }
    }
    Ok(())
}
/// Return literal static module ranges, rejecting dependencies in leaf mode.
pub(super) fn references(source: &str, leaf: bool) -> Result<Vec<Range<usize>>, String> {
    if source.len() as u64 > MAX_SINGLE_FILE_BYTES {
        return Err("bindgen module exceeds safety limit".into());
    }
    let mut lex = Lex {
        source,
        ..Lex::default()
    };
    let mut ranges = Vec::new();
    loop {
        let previous = lex.last;
        let token = lex.token()?;
        if token.is_empty() {
            break;
        }
        if !matches!(token, "import" | "export") || matches!(previous, "." | "?.") {
            continue;
        }
        let top = lex.depth == 0;
        let next = lex.token()?;
        if token == "import" && next == "." && lex.token()? == "meta" {
            continue;
        }
        if !top {
            return Err(INVALID.into());
        }
        if token == "export" && LOCAL_EXPORTS.contains(&next) {
            continue;
        }
        if next != "{" {
            return Err(INVALID.into());
        }
        named(&mut lex)?;
        let next = lex.token()?;
        if token == "export" && next == ";" {
            continue;
        }
        if leaf || next != "from" {
            return Err(INVALID.into());
        }
        let literal = lex.token()?;
        if literal.len() < 2 || !matches!(literal.as_bytes()[0], b'\'' | b'"') {
            return Err(INVALID.into());
        }
        ranges.push(lex.pos - literal.len() + 1..lex.pos - 1);
        if lex.token()? != ";" {
            return Err(INVALID.into());
        }
    }
    Ok(ranges)
}
/// Visit actual comments in source order using the same slash context as module recognition.
pub(super) fn visit_comments(
    source: &str,
    mut visit: impl FnMut(Range<usize>),
) -> Result<(), String> {
    let mut lex = Lex {
        source,
        ..Lex::default()
    };
    while !lex.token_with(&mut visit)?.is_empty() {}
    Ok(())
}
#[derive(Default)]
struct Lex<'a> {
    source: &'a str,
    pos: usize,
    last: &'a str,
    depth: usize,
    templates: Vec<usize>,
    value: bool,
    ambiguous: bool,
}
impl<'a> Lex<'a> {
    fn token(&mut self) -> Result<&'a str, String> {
        self.token_with(&mut |_| {})
    }
    fn token_with(&mut self, visit: &mut impl FnMut(Range<usize>)) -> Result<&'a str, String> {
        let bytes = self.source.as_bytes();
        loop {
            let start = self.pos;
            let Some(&b) = bytes.get(start) else {
                if self.depth != 0 || !self.templates.is_empty() {
                    return Err(INVALID.into());
                }
                return Ok("");
            };
            self.pos += 1;
            if self.templates.last() == Some(&self.depth) {
                if b == b'\\' {
                    self.pos += 1;
                } else if b == b'`' {
                    self.templates.pop();
                    self.last = "`";
                    self.value = true;
                    self.ambiguous = false;
                    return Ok(self.last);
                } else if b == b'$' && bytes.get(self.pos) == Some(&b'{') {
                    self.pos += 1;
                    self.depth += 1;
                    self.last = "(";
                    self.value = false;
                    self.ambiguous = false;
                }
                continue;
            }
            if matches!(
                bytes.get(start..start + 3),
                Some(b"\xe2\x80\xa8" | b"\xe2\x80\xa9")
            ) {
                self.pos = start + 3;
                continue;
            }
            if b.is_ascii_whitespace() {
                continue;
            }
            if b == b'/' && bytes.get(self.pos) == Some(&b'/') {
                let rest = &self.source[self.pos..];
                self.pos += rest
                    .char_indices()
                    .find(|(_, c)| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
                    .map_or(rest.len(), |(offset, c)| offset + c.len_utf8());
                visit(start..self.pos);
                continue;
            }
            if b == b'/' && bytes.get(self.pos) == Some(&b'*') {
                let end = self.source[self.pos + 1..].find("*/").ok_or(INVALID)?;
                self.pos += end + 3;
                visit(start..self.pos);
                continue;
            }
            if b == b'`' {
                self.templates.push(self.depth);
                continue;
            }
            let (mut value, mut ambiguous) = (false, false);
            if matches!(b, b'\'' | b'"') {
                self.pos = super::quoted_end(self.source, start, false)?;
                value = true;
            } else if b == b'/' {
                // shortcut: reject ambiguous slash contexts, extend only for new bindgen output.
                if self.ambiguous || matches!(self.last, ")" | "}" | "]" | "++" | "--" | "of") {
                    return Err(INVALID.into());
                }
                if !self.value {
                    self.pos = super::quoted_end(self.source, start, true)?;
                    value = true;
                    while bytes.get(self.pos).is_some_and(u8::is_ascii_alphabetic) {
                        self.pos += 1;
                    }
                }
            } else if b == b'.' && bytes.get(self.pos..self.pos + 2) == Some(b"..") {
                self.pos += 2;
            } else if b == b'.' && bytes.get(self.pos) == Some(&b'.') {
                return Err(INVALID.into());
            } else if b.is_ascii_digit()
                || (b == b'.' && bytes.get(self.pos).is_some_and(u8::is_ascii_digit))
            {
                self.number(start)?;
                value = true;
            } else if b.is_ascii_alphanumeric() || b"_$".contains(&b) {
                while bytes
                    .get(self.pos)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b"_$".contains(b))
                {
                    self.pos += 1;
                }
                let word = &self.source[start..self.pos];
                value = self.last == "." || !OPERANDS.split_ascii_whitespace().any(|w| w == word);
                ambiguous = self.last != "."
                    && (AMBIGUOUS.split_ascii_whitespace().any(|w| w == word)
                        || matches!(self.last, "break" | "continue"));
            } else if matches!(b, b'+' | b'-') && bytes.get(self.pos) == Some(&b) {
                self.pos += 1;
            } else if b"({[".contains(&b) {
                self.depth += 1;
            } else if b")}]".contains(&b) {
                self.depth = self.depth.checked_sub(1).ok_or(INVALID)?;
            } else if !b.is_ascii() || b == b'\\' {
                return Err(INVALID.into());
            }
            self.value = value;
            self.ambiguous = ambiguous;
            self.last = &self.source[start..self.pos];
            return Ok(self.last);
        }
    }
    fn number(&mut self, start: usize) -> Result<(), String> {
        let bytes = self.source.as_bytes();
        let radix = match bytes.get(start..start + 2) {
            Some(b"0x" | b"0X") => 16,
            Some(b"0o" | b"0O") => 8,
            Some(b"0b" | b"0B") => 2,
            _ => 10,
        };
        self.pos = start + if radix == 10 { 0 } else { 2 };
        let integer = self.digits(radix)?;
        let mut bigint = true;
        if radix == 10 {
            if bytes.get(self.pos) == Some(&b'.') {
                bigint = false;
                self.pos += 1;
                self.digits(10)?;
            }
            if matches!(bytes.get(self.pos), Some(b'e' | b'E')) {
                bigint = false;
                self.pos += 1;
                if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                if !self.digits(10)? {
                    return Err(INVALID.into());
                }
            }
        } else if !integer {
            return Err(INVALID.into());
        }
        if bigint && bytes.get(self.pos) == Some(&b'n') {
            self.pos += 1;
        }
        if bytes
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_alphanumeric() || b"_$".contains(b))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn digits(&mut self, radix: u32) -> Result<bool, String> {
        let bytes = self.source.as_bytes();
        let start = self.pos;
        while bytes
            .get(self.pos)
            .is_some_and(|b| char::from(*b).is_digit(radix))
        {
            self.pos += 1;
            if bytes.get(self.pos) == Some(&b'_') {
                self.pos += 1;
                if !bytes
                    .get(self.pos)
                    .is_some_and(|b| char::from(*b).is_digit(radix))
                {
                    return Err(INVALID.into());
                }
            }
        }
        Ok(self.pos != start)
    }
}
