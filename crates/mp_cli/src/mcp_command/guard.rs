//! Shared root-containment and CLI flag-injection guards for `mp mcp` and `mp serve`.

use std::io::{BufRead, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use crate::{CliError, EXIT_VALIDATION};

/// Result of reading one bounded stdio request line.
pub(crate) enum LineRead {
    Eof,
    TooLong,
    Ok,
}

/// Read a single newline-delimited UTF-8 request line without allocating past `max_bytes`.
pub(crate) fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> Result<LineRead, CliError> {
    buf.clear();
    let limit = max_bytes.saturating_add(1) as u64;
    let n = Read::take(&mut *reader, limit)
        .read_until(b'\n', buf)
        .map_err(|e| CliError::toolchain(format!("stdin read failed: {e}")))?;
    if n == 0 {
        return Ok(LineRead::Eof);
    }
    if buf.len() > max_bytes {
        if buf.last() != Some(&b'\n') {
            discard_to_newline(reader)?;
        }
        buf.clear();
        return Ok(LineRead::TooLong);
    }
    Ok(LineRead::Ok)
}

fn discard_to_newline(reader: &mut impl BufRead) -> Result<(), CliError> {
    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| CliError::toolchain(format!("stdin read failed: {e}")))?;
        if chunk.is_empty() {
            return Ok(());
        }
        if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
            reader.consume(pos + 1);
            return Ok(());
        }
        let len = chunk.len();
        reader.consume(len);
    }
}

/// Canonicalize a server root once at startup, falling back to an absolute path
/// only if the directory does not exist yet.
pub(crate) fn canonicalize_root(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// Reject any caller-supplied positional or option value beginning with `'-'`.
pub(crate) fn reject_flag_injection(field: &str, value: &str) -> Result<(), (u8, Value)> {
    if value.starts_with('-') {
        return Err(flag_injection_error(field, value));
    }
    Ok(())
}

/// Resolve and verify that `raw` stays strictly inside `canon_root`.
///
/// Supports non-existent output paths by canonicalizing their deepest existing
/// ancestor directory while failing closed on dangling symlinks, `..` escapes,
/// and symlink escapes.
pub(crate) fn contain_path(
    canon_root: &Path,
    raw: &str,
    field: &str,
    allow_empty_as_root: bool,
) -> Result<String, (u8, Value)> {
    reject_flag_injection(field, raw)?;
    if raw.is_empty() {
        return if allow_empty_as_root {
            Ok(canon_root.to_string_lossy().into_owned())
        } else {
            Err(path_escape_error(
                field,
                raw,
                "path argument must not be empty",
            ))
        };
    }
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        let resolved = resolve_absolute_checked(candidate, field, raw)?;
        if !resolved.starts_with(canon_root) {
            return Err(path_escape_error(field, raw, "escapes server root"));
        }
        return Ok(resolved.to_string_lossy().into_owned());
    }
    mp_platform::assets::resolve_within(canon_root, Path::new(""), raw)
        .map(|rel| canon_root.join(rel).to_string_lossy().into_owned())
        .map_err(|e| path_escape_error(field, raw, &format!("escapes server root: {e}")))
}

/// Validate `mp playtest --from`, allowing either a non-negative integer tick
/// or a contained snapshot file path.
pub(crate) fn contain_optional_from(canon_root: &Path, raw: &str) -> Result<String, (u8, Value)> {
    reject_flag_injection("from", raw)?;
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(raw.to_owned());
    }
    contain_path(canon_root, raw, "from", false)
}

fn resolve_absolute_checked(path: &Path, field: &str, raw: &str) -> Result<PathBuf, (u8, Value)> {
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    loop {
        match std::fs::symlink_metadata(&existing) {
            Ok(_) => break,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let Some(name) = existing.file_name() else {
                    return Err(path_escape_error(field, raw, "cannot resolve path root"));
                };
                tail.push(name.to_os_string());
                if !existing.pop() {
                    return Err(path_escape_error(field, raw, "cannot resolve path parent"));
                }
            }
            Err(e) => {
                return Err(path_escape_error(
                    field,
                    raw,
                    &format!("cannot inspect path prefix: {e}"),
                ));
            }
        }
    }
    // Fails closed on dangling symlinks inside `existing`.
    let mut resolved = std::fs::canonicalize(&existing)
        .map_err(|e| path_escape_error(field, raw, &format!("cannot canonicalize path: {e}")))?;
    for seg in tail.into_iter().rev() {
        let mut comps = Path::new(&seg).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(name)), None) => resolved.push(name),
            (Some(Component::CurDir), None) => {}
            _ => return Err(path_escape_error(field, raw, "invalid path segment")),
        }
    }
    Ok(resolved)
}

fn flag_injection_error(field: &str, value: &str) -> (u8, Value) {
    (
        EXIT_VALIDATION,
        json!({
            "ok": false,
            "exit_code": EXIT_VALIDATION,
            "error_code": "FLAG_INJECTION",
            "error": format!("argument `{field}` must not start with `-`: `{value}`"),
        }),
    )
}

fn path_escape_error(field: &str, raw: &str, reason: &str) -> (u8, Value) {
    (
        EXIT_VALIDATION,
        json!({
            "ok": false,
            "exit_code": EXIT_VALIDATION,
            "error_code": "PATH_ESCAPE",
            "error": format!("argument `{field}` (`{raw}`) {reason}"),
        }),
    )
}
