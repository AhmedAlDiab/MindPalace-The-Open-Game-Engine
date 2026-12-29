//! `mp serve`: long-lived JSON-line protocol server over stdio.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::mcp_command::guard::{canonicalize_root, contain_path, reject_flag_injection};
use crate::{CliError, EXIT_VALIDATION};

mod session;

use session::ServeSession;

/// Wire protocol version negotiated during the mandatory `hello` handshake.
pub(crate) const PROTOCOL_VERSION: u32 = 1;

pub(crate) fn run(path: &Path, session_dir: Option<&Path>) -> Result<u8, CliError> {
    let _session = ServeSession::acquire(session_dir)?;
    let canon_root = canonicalize_root(path);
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
        let (code, result) = dispatch_op(&exe, &canon_root, _session.dir(), op, &params);
        write_line(
            &mut writer,
            &json!({ "id": id, "ok": code == 0, "exit_code": code, "result": result }),
        )?;
    }
    Ok(0)
}

fn dispatch_op(
    exe: &Path,
    canon_root: &Path,
    session_dir: &Path,
    op: &str,
    params: &Value,
) -> (u8, Value) {
    let target = match params.get("path").and_then(Value::as_str) {
        Some(p) => match contain_path(canon_root, p, "path", true) {
            Ok(safe) => safe,
            Err(err) => return err,
        },
        None => canon_root.to_string_lossy().into_owned(),
    };
    let args = match op {
        "validate" => vec!["validate".to_owned(), target, "--json".to_owned()],
        "map" => vec!["map".to_owned(), target, "--json".to_owned()],
        "graph" => {
            let mut a = vec!["graph".to_owned(), "query".to_owned(), target];
            let qop = params.get("op").and_then(Value::as_str).unwrap_or("find");
            if let Err(err) = reject_flag_injection("op", qop) {
                return err;
            }
            a.extend(["--op".to_owned(), qop.to_owned()]);
            for (key, flag) in [
                ("symbol", "--symbol"),
                ("kind", "--kind"),
                ("direction", "--direction"),
                ("scope", "--scope"),
            ] {
                if let Some(val) = params.get(key).and_then(Value::as_str) {
                    if let Err(err) = reject_flag_injection(key, val) {
                        return err;
                    }
                    a.extend([flag.to_owned(), val.to_owned()]);
                }
            }
            for (key, flag) in [
                ("depth", "--depth"),
                ("limit", "--limit"),
                ("max_bytes", "--max-bytes"),
            ] {
                if let Some(n) = params.get(key).and_then(Value::as_u64) {
                    a.extend([flag.to_owned(), n.to_string()]);
                }
            }
            for (key, flag) in [
                ("exclude_tests", "--exclude-tests"),
                ("include_ambiguous", "--include-ambiguous"),
                ("allow_stale", "--allow-stale"),
                ("verbose", "--verbose"),
            ] {
                if params.get(key).and_then(Value::as_bool) == Some(true) {
                    a.push(flag.to_owned());
                }
            }
            if let Some(o) = params.get("out").and_then(Value::as_str) {
                let safe_out = match contain_path(canon_root, o, "out", false) {
                    Ok(safe) => safe,
                    Err(err) => return err,
                };
                a.extend(["--out".to_owned(), safe_out]);
            }
            a.push("--json".to_owned());
            a
        }
        "schema" => {
            let comp = params
                .get("component")
                .and_then(Value::as_str)
                .unwrap_or("digest");
            if let Err(err) = reject_flag_injection("component", comp) {
                return err;
            }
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
                let safe_out = match contain_path(canon_root, o, "out", false) {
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
                if let Err(err) = reject_flag_injection("expect_rev", r) {
                    return err;
                }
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
    match cmd.output() {
        Ok(out) => {
            let code = match out.status.code() {
                Some(c @ 0..=5) => c as u8,
                _ => 4,
            };
            parse_child_output(code, &out.stdout, &out.stderr)
        }
        Err(e) => (4, json!({ "ok": false, "error": e.to_string() })),
    }
}

fn parse_child_output(code: u8, stdout: &[u8], stderr: &[u8]) -> (u8, Value) {
    match serde_json::from_slice::<Value>(stdout) {
        Ok(val) => (code, val),
        Err(e) => {
            let err_code = if code == 0 { 4 } else { code };
            let err_text = String::from_utf8_lossy(stderr).trim().to_owned();
            let msg = if err_text.is_empty() {
                format!("child exited {code} with non-JSON stdout: {e}")
            } else {
                err_text
            };
            (err_code, json!({ "ok": false, "error": msg }))
        }
    }
}

fn write_line(writer: &mut impl Write, value: &Value) -> Result<(), CliError> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
    writeln!(writer, "{encoded}")
        .and_then(|_| writer.flush())
        .map_err(|e| CliError::toolchain(format!("stdout write failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_json_stdout_on_exit_zero_is_an_error() {
        let (code, val) = parse_child_output(0, b"not json", b"");
        assert_eq!(code, 4);
        assert_eq!(val["ok"], false);
        assert!(val["error"].as_str().unwrap().contains("non-JSON stdout"));
    }
}
