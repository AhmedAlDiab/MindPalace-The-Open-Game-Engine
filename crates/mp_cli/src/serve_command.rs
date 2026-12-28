//! `mp serve`: long-lived JSON-line protocol server over stdio.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::{CliError, EXIT_VALIDATION};

mod session;

use session::ServeSession;

/// Wire protocol version negotiated during the mandatory `hello` handshake.
pub(crate) const PROTOCOL_VERSION: u32 = 1;

pub(crate) fn run(path: &Path, session_dir: Option<&Path>) -> Result<u8, CliError> {
    let _session = ServeSession::acquire(session_dir)?;
    let root_str = path.to_string_lossy().into_owned();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    // 1. Mandatory hello handshake (fail closed on version mismatch).
    let mut hello_line = String::new();
    let bytes = reader
        .read_line(&mut hello_line)
        .map_err(|e| CliError::toolchain(format!("could not read hello frame: {e}")))?;
    if bytes == 0 {
        return Ok(0);
    }
    let hello: Value = serde_json::from_str(hello_line.trim()).map_err(|e| {
        let _ = write_line(
            &mut writer,
            &json!({
                "type": "error",
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error_code": "INVALID_HELLO",
                "error": format!("invalid hello JSON: {e}"),
            }),
        );
        CliError::validation(format!("invalid hello JSON: {e}")).reported_if(true)
    })?;
    let msg_type = hello.get("type").and_then(Value::as_str).unwrap_or("");
    let client_ver = hello.get("protocol_version").and_then(Value::as_u64);
    if msg_type != "hello" || client_ver != Some(u64::from(PROTOCOL_VERSION)) {
        let found = client_ver.map_or_else(|| "missing".to_owned(), |v| v.to_string());
        let msg = format!("protocol version mismatch: client {found} != server {PROTOCOL_VERSION}");
        let _ = write_line(
            &mut writer,
            &json!({
                "type": "error",
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error_code": "PROTOCOL_VERSION_MISMATCH",
                "client_version": client_ver,
                "server_version": PROTOCOL_VERSION,
                "error": msg,
            }),
        );
        return Ok(EXIT_VALIDATION);
    }
    write_line(
        &mut writer,
        &json!({
            "type": "hello_ack",
            "ok": true,
            "protocol_version": PROTOCOL_VERSION,
            "server_version": env!("CARGO_PKG_VERSION"),
        }),
    )?;

    // 2. Request loop (reuses loaded executable path & project root).
    let exe = std::env::current_exe()
        .map_err(|e| CliError::toolchain(format!("could not locate mp: {e}")))?;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| CliError::toolchain(format!("stdin read failed: {e}")))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                write_line(
                    &mut writer,
                    &json!({
                        "id": Value::Null,
                        "ok": false,
                        "exit_code": EXIT_VALIDATION,
                        "error": format!("invalid request JSON: {e}"),
                    }),
                )?;
                continue;
            }
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let op = req.get("op").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        if op == "shutdown" {
            write_line(
                &mut writer,
                &json!({ "id": id, "ok": true, "exit_code": 0, "result": { "status": "bye" } }),
            )?;
            break;
        }
        if op == "ping" {
            write_line(
                &mut writer,
                &json!({ "id": id, "ok": true, "exit_code": 0, "result": { "pong": true } }),
            )?;
            continue;
        }
        let (code, result) = dispatch_op(&exe, &root_str, _session.dir(), op, &params);
        write_line(
            &mut writer,
            &json!({ "id": id, "ok": code == 0, "exit_code": code, "result": result }),
        )?;
    }
    Ok(0)
}

fn contain_path(root: &str, raw: &str) -> Result<String, (u8, Value)> {
    let root_path = Path::new(root);
    let candidate = Path::new(raw);
    let rel_str = if candidate.is_absolute() {
        let canon_root =
            std::fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
        let resolved = resolve_absolute_path(candidate);
        if !resolved.starts_with(&canon_root) {
            return Err((
                EXIT_VALIDATION,
                json!({
                    "ok": false,
                    "error_code": "PATH_ESCAPE",
                    "error": format!("path `{raw}` escapes serve root"),
                }),
            ));
        }
        return Ok(resolved.to_string_lossy().into_owned());
    } else {
        raw
    };
    mp_platform::assets::resolve_within(root_path, Path::new(""), rel_str)
        .map(|rel| root_path.join(rel).to_string_lossy().into_owned())
        .map_err(|e| {
            (
                EXIT_VALIDATION,
                json!({
                    "ok": false,
                    "error_code": "PATH_ESCAPE",
                    "error": format!("path `{raw}` escapes serve root: {e}"),
                }),
            )
        })
}

fn resolve_absolute_path(path: &Path) -> std::path::PathBuf {
    use std::path::{Component, PathBuf};

    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        if !existing.pop() {
            break;
        }
    }
    let mut resolved = std::fs::canonicalize(&existing).unwrap_or(existing);
    for seg in tail.into_iter().rev() {
        let seg_path = Path::new(&seg);
        if let Some(comp) = seg_path.components().next() {
            match comp {
                Component::ParentDir => {
                    resolved.pop();
                }
                Component::CurDir => {}
                Component::Normal(n) => resolved.push(n),
                _ => resolved.push(&seg),
            }
        }
    }
    // Also fold any `..` / `.` components that appeared before the missing prefix.
    let mut normalized = PathBuf::new();
    for comp in resolved.components() {
        match comp {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn dispatch_op(
    exe: &Path,
    root: &str,
    session_dir: &Path,
    op: &str,
    params: &Value,
) -> (u8, Value) {
    let target = match params.get("path").and_then(Value::as_str) {
        Some(p) => match contain_path(root, p) {
            Ok(safe) => safe,
            Err(err) => return err,
        },
        None => root.to_owned(),
    };
    let mut args = match op {
        "validate" => vec!["validate".to_owned(), target, "--json".to_owned()],
        "map" => vec!["map".to_owned(), target, "--json".to_owned()],
        "schema" => {
            let comp = params
                .get("component")
                .and_then(Value::as_str)
                .unwrap_or("digest");
            vec!["schema".to_owned(), comp.to_owned(), "--json".to_owned()]
        }
        "sim" => {
            let mut a = vec!["sim".to_owned(), target, "--json".to_owned()];
            if let Some(t) = params.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(s) = params.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            a
        }
        "playtest" => {
            let mut a = vec!["playtest".to_owned(), target, "--json".to_owned()];
            if let Some(t) = params.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(o) = params.get("out").and_then(Value::as_str) {
                let safe_out = match contain_path(root, o) {
                    Ok(safe) => safe,
                    Err(err) => return err,
                };
                a.extend(["--out".to_owned(), safe_out]);
            }
            a
        }
        "scene_patch" => {
            let patch = params
                .get("patch")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "[]".to_owned());
            let mut a = vec![
                "scene".to_owned(),
                "patch".to_owned(),
                target,
                patch,
                "--json".to_owned(),
            ];
            if let Some(r) = params.get("expect_rev").and_then(Value::as_str) {
                a.extend(["--expect-rev".to_owned(), r.to_owned()]);
            }
            if params.get("dry_run").and_then(Value::as_bool) == Some(true) {
                a.push("--dry-run".to_owned());
            }
            a
        }
        other => {
            return (
                EXIT_VALIDATION,
                json!({ "error_code": "UNKNOWN_OP", "error": format!("unknown serve op `{other}`") }),
            );
        }
    };
    let mut cmd = Command::new(exe);
    cmd.args(&args).env("MP_HEADLESS_STATE_DIR", session_dir);
    let _ = &mut args;
    match cmd.output() {
        Ok(out) => {
            let code = match out.status.code() {
                Some(c @ 0..=5) => c as u8,
                _ => 4,
            };
            let val = serde_json::from_slice::<Value>(&out.stdout).unwrap_or_else(|_| {
                json!({ "ok": false, "error": String::from_utf8_lossy(&out.stderr).trim().to_owned() })
            });
            (code, val)
        }
        Err(e) => (4, json!({ "ok": false, "error": e.to_string() })),
    }
}

fn write_line(writer: &mut impl Write, value: &Value) -> Result<(), CliError> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
    writeln!(writer, "{encoded}")
        .and_then(|_| writer.flush())
        .map_err(|e| CliError::toolchain(format!("stdout write failed: {e}")))
}
