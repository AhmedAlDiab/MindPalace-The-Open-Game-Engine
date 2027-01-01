//! Bounded recognition of bindgen's named, literal leaf-module declarations.
use std::collections::{BTreeMap, BTreeSet};

use super::single_file::{MAX_SINGLE_FILE_BYTES, encode_base64};
use super::validate_single::decode_base64;
const PREFIX: &str = "data:text/javascript;base64,";
const INVALID: &str = "unsupported or ambiguous bindgen module syntax";
#[path = "inline_module_lexer.rs"]
mod lexer;
use lexer::references;
/// Preserve non-comment bytes and line ends, falling back to the original on ambiguity.
pub(super) fn strip_lexed_comments(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    let result = lexer::visit_comments(source, |range| {
        output.push_str(&source[cursor..range.start]);
        output.extend(
            source[range.clone()]
                .chars()
                .filter(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')),
        );
        cursor = range.end;
    });
    if result.is_err() {
        return source.to_owned();
    }
    output.push_str(&source[cursor..]);
    output
}
/// Return the exclusive literal end, rejecting regex line terminators even after escapes.
pub(super) fn quoted_end(source: &str, start: usize, regex: bool) -> Result<usize, String> {
    let bytes = source.as_bytes();
    let quote = bytes[start];
    let line_end = |pos| {
        matches!(bytes.get(pos), Some(b'\r' | b'\n'))
            || (regex
                && matches!(
                    bytes.get(pos..pos + 3),
                    Some(b"\xe2\x80\xa8" | b"\xe2\x80\xa9")
                ))
    };
    let mut pos = start + 1;
    let mut class = false;
    while let Some(&b) = bytes.get(pos) {
        if line_end(pos) {
            return Err(INVALID.into());
        }
        pos += 1;
        if b == b'\\' {
            if regex && line_end(pos) {
                return Err(INVALID.into());
            }
            pos += 1;
        } else if b == quote && !class {
            return Ok(pos);
        } else if regex && matches!(b, b'[' | b']') {
            class = b == b'[';
        }
    }
    Err(INVALID.into())
}
/// Inline only staged, dependency-free snippet modules without changing bindings.
pub(super) fn rewrite_glue(
    glue: &str,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<String, String> {
    let ranges = references(glue, false)?;
    let mut modules = BTreeMap::new();
    let mut identities = BTreeMap::new();
    let mut length = glue.len();
    for range in &ranges {
        let key = glue[range.clone()].strip_prefix("./").ok_or(INVALID)?;
        if !snippet_key(key) {
            return Err("invalid bindgen snippet path".into());
        }
        let bytes = files.get(key).ok_or("missing staged bindgen snippet")?;
        if modules.insert(key, bytes).is_none() {
            check_leaf(bytes)?;
            if identities.insert(bytes.as_slice(), key).is_some() {
                return Err("distinct bindgen snippets have identical module bytes".into());
            }
        }
        let expanded = bytes.len().div_ceil(3).checked_mul(4).ok_or(INVALID)?;
        length = length
            .checked_sub(range.len())
            .and_then(|n| n.checked_add(expanded))
            .and_then(|n| n.checked_add(PREFIX.len()))
            .filter(|n| *n as u64 <= MAX_SINGLE_FILE_BYTES)
            .ok_or("inlined bindgen glue exceeds safety limit")?;
    }
    if !identities.is_empty() {
        for (key, bytes) in files {
            if snippet_key(key)
                && let Some(original) = identities.get(bytes.as_slice())
                && *original != key
            {
                return Err("distinct bindgen snippets have identical module bytes".into());
            }
        }
    }
    let encoded: BTreeMap<_, _> = modules
        .into_iter()
        .map(|(key, bytes)| (key, encode_base64(bytes)))
        .collect();
    let mut output = String::with_capacity(length);
    let mut cursor = 0;
    for range in ranges {
        output.push_str(&glue[cursor..range.start]);
        output.push_str(PREFIX);
        output.push_str(&encoded[&glue[range.clone()][2..]]);
        cursor = range.end;
    }
    output.push_str(&glue[cursor..]);
    Ok(output)
}
/// Require canonical inline modules bound to exact, validated bundled leaf bytes.
pub(super) fn validate_glue(glue: &str, files: &BTreeMap<String, String>) -> Result<(), String> {
    let mut payloads = BTreeSet::new();
    for range in references(glue, false)? {
        let payload = glue[range]
            .strip_prefix(PREFIX)
            .ok_or("unresolved bindgen module")?;
        payloads.insert(payload);
    }
    if payloads.is_empty() {
        return Ok(());
    }
    let mut matched = BTreeSet::new();
    for (key, value) in files {
        let payload = value.as_str();
        if payloads.contains(payload) && snippet_key(key) && !matched.insert(payload) {
            return Err("distinct bindgen snippets have identical module bytes".into());
        }
    }
    for payload in payloads {
        if !matched.contains(payload) {
            return Err("inline bindgen module does not match a bundled snippet".into());
        }
        let bytes = decode_base64(payload).ok_or("invalid inline module base64")?;
        if encode_base64(&bytes) != payload {
            return Err("noncanonical inline module base64".into());
        }
        check_leaf(&bytes)?;
    }
    Ok(())
}
fn snippet_key(key: &str) -> bool {
    key.starts_with("snippets/")
        && key.ends_with(".js")
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
        && mp_web::validate_bundle_path(key).is_ok()
}
fn check_leaf(bytes: &[u8]) -> Result<(), String> {
    let source = std::str::from_utf8(bytes).map_err(|_| "bindgen snippet is not UTF-8")?;
    references(source, true)?;
    let inspection = strip_lexed_comments(source);
    if source.contains("wasi_snapshot_preview1") || super::validate::has_external_url(&inspection) {
        return Err("bindgen snippet contains forbidden URL or WASI source".into());
    }
    Ok(())
}
#[cfg(test)]
#[path = "inline_modules_tests.rs"]
mod tests;
