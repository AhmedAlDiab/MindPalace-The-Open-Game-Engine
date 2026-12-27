//! `mp mcp`: lean 7-tool JSON-RPC 2.0 MCP facade over stdio.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::CliError;

mod tools;

pub(crate) use tools::tool_names;

/// Hard byte ceiling on the serialized `mp mcp --tools` JSON payload.
pub(crate) const MAX_TOOLS_SCHEMA_BYTES: usize = 8_192;

pub(crate) fn run(path: &Path, print_tools: bool) -> Result<u8, CliError> {
    let defs = tools::tool_definitions();
    if print_tools {
        let encoded = serde_json::to_string_pretty(&defs)
            .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
        debug_assert!(encoded.len() <= MAX_TOOLS_SCHEMA_BYTES);
        println!("{encoded}");
        return Ok(0);
    }

    let root = path.to_string_lossy().into_owned();
    let exe = std::env::current_exe()
        .map_err(|e| CliError::toolchain(format!("could not locate mp: {e}")))?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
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
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            write_line(
                &mut writer,
                &json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": "parse error" }
                }),
            )?;
            continue;
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "notifications/initialized" => continue,
            "initialize" => {
                if let Some(id) = id {
                    write_line(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "protocolVersion": "2024-11-05",
                                "capabilities": { "tools": {} },
                                "serverInfo": {
                                    "name": "mp",
                                    "version": env!("CARGO_PKG_VERSION")
                                }
                            }
                        }),
                    )?;
                }
            }
            "tools/list" => {
                if let Some(id) = id {
                    write_line(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "tools": defs }
                        }),
                    )?;
                }
            }
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let (code, body) = call_tool(&exe, &root, name, &args);
                if let Some(id) = id {
                    write_line(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": body }],
                                "isError": code != 0
                            }
                        }),
                    )?;
                }
            }
            _ => {
                if let Some(id) = id {
                    write_line(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": format!("method not found: {method}") }
                        }),
                    )?;
                }
            }
        }
    }
    Ok(0)
}

fn call_tool(exe: &Path, root: &str, name: &str, args: &Value) -> (u8, String) {
    let target = args.get("path").and_then(Value::as_str).unwrap_or(root);
    let cli_args = match name {
        "mp_validate" => vec![
            "validate".to_owned(),
            target.to_owned(),
            "--json".to_owned(),
        ],
        "mp_check" => {
            let mut a = vec!["check".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if args.get("skip_snap").and_then(Value::as_bool) == Some(true) {
                a.push("--skip-snap".to_owned());
            }
            a
        }
        "mp_sim" => {
            let mut a = vec!["sim".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            if let Some(m) = args.get("metrics").and_then(Value::as_str) {
                a.extend(["--metrics".to_owned(), m.to_owned()]);
            }
            a
        }
        "mp_snap" => {
            let scene = args.get("scene").and_then(Value::as_str).unwrap_or(root);
            let mut a = vec![
                "snap".to_owned(),
                "--scene".to_owned(),
                scene.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend(["--out".to_owned(), o.to_owned()]);
            }
            if args.get("matrix").and_then(Value::as_bool) == Some(true) {
                a.push("--matrix".to_owned());
            }
            if let Some(q) = args.get("query").and_then(Value::as_str) {
                a.extend(["--query".to_owned(), q.to_owned()]);
            }
            if args.get("ascii").and_then(Value::as_bool) == Some(true) {
                a.push("--ascii".to_owned());
            }
            if args.get("dom").and_then(Value::as_bool) == Some(true) {
                a.push("--dom".to_owned());
            }
            a
        }
        "mp_perceive" => {
            let mut a = vec![
                "perceive".to_owned(),
                target.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            a
        }
        "mp_playtest" => {
            let mut a = vec![
                "playtest".to_owned(),
                target.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(f) = args.get("from").and_then(Value::as_str) {
                a.extend(["--from".to_owned(), f.to_owned()]);
            }
            if let Some(w) = args.get("stuck_window").and_then(Value::as_u64) {
                a.extend(["--stuck-window".to_owned(), w.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend(["--out".to_owned(), o.to_owned()]);
            }
            a
        }
        "mp_scene_patch" => {
            let patch = args
                .get("patch")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "[]".to_owned());
            let mut a = vec![
                "scene".to_owned(),
                "patch".to_owned(),
                target.to_owned(),
                patch,
                "--json".to_owned(),
            ];
            if let Some(r) = args.get("expect_rev").and_then(Value::as_str) {
                a.extend(["--expect-rev".to_owned(), r.to_owned()]);
            }
            if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                a.push("--dry-run".to_owned());
            }
            a
        }
        "mp_schema" => {
            let comp = args
                .get("component")
                .and_then(Value::as_str)
                .unwrap_or("digest");
            let mut a = vec!["schema".to_owned(), comp.to_owned(), "--json".to_owned()];
            if args.get("three_d").and_then(Value::as_bool) == Some(true) {
                a.push("--3d".to_owned());
            }
            a
        }
        other => {
            return (
                1,
                json!({ "ok": false, "exit_code": 1, "error": format!("unknown tool `{other}`") })
                    .to_string(),
            );
        }
    };
    match Command::new(exe).args(&cli_args).output() {
        Ok(out) => {
            let code = match out.status.code() {
                Some(c @ 0..=5) => c as u8,
                _ => 4,
            };
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            let body = if text.is_empty() {
                json!({ "ok": false, "exit_code": code, "error": String::from_utf8_lossy(&out.stderr).trim() }).to_string()
            } else {
                text
            };
            (code, body)
        }
        Err(e) => (
            4,
            json!({ "ok": false, "exit_code": 4, "error": e.to_string() }).to_string(),
        ),
    }
}

fn write_line(writer: &mut impl Write, value: &Value) -> Result<(), CliError> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
    writeln!(writer, "{encoded}")
        .and_then(|_| writer.flush())
        .map_err(|e| CliError::toolchain(format!("stdout write failed: {e}")))
}
