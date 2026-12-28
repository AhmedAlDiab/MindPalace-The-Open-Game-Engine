//! `mp mcp`: lean 12-tool JSON-RPC 2.0 MCP facade over stdio.

use std::io::{BufRead, Write};
use std::path::Path;

use clap::ValueEnum;
use serde_json::{Value, json};

use crate::CliError;

mod configure;
mod dispatch;
mod tools;

pub(crate) use configure::{ConfigureOptions, McpClient, run as run_configure};
use dispatch::call_tool;
pub(crate) use tools::tool_names;

/// Hard byte ceiling on the serialized `mp mcp --tools` JSON payload.
pub(crate) const MAX_TOOLS_SCHEMA_BYTES: usize = 8_192;

/// Server-enforced execution mode for `mp mcp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum McpMode {
    /// Allow all registered tools (default).
    #[default]
    Open,
    /// Allow inspection tools and dry-run patches; reject disk-mutating calls.
    Cautious,
    /// Reject all mutating (`readOnlyHint: false`) tools before dispatch.
    Strict,
}

impl McpMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Cautious => "cautious",
            Self::Strict => "strict",
        }
    }
}

pub(crate) fn run(
    path: &Path,
    print_tools: bool,
    read_only: bool,
    mode: McpMode,
) -> Result<u8, CliError> {
    let effective_mode = if read_only { McpMode::Strict } else { mode };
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
    let mut policy_violated = false;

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
                if let Some(reason) = policy_rejection(effective_mode, name, &args) {
                    policy_violated = true;
                    if let Some(id) = id {
                        write_line(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": {
                                    "code": -32001,
                                    "message": format!("read_only_violation: {reason}"),
                                    "data": {
                                        "error_code": "read_only_violation",
                                        "exit_code": 5,
                                        "mode": effective_mode.as_str(),
                                        "tool": name
                                    }
                                }
                            }),
                        )?;
                    }
                    continue;
                }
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
    if policy_violated && effective_mode == McpMode::Strict {
        Ok(5)
    } else {
        Ok(0)
    }
}

fn policy_rejection(mode: McpMode, name: &str, args: &Value) -> Option<String> {
    if !tools::is_mutating_tool(name) {
        return None;
    }
    match mode {
        McpMode::Open => None,
        McpMode::Cautious => {
            if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                None
            } else {
                Some(format!(
                    "tool `{name}` blocked in `cautious` mode (pass dry_run: true or restart with --mode open)"
                ))
            }
        }
        McpMode::Strict => Some(format!("tool `{name}` blocked in `strict` read-only mode")),
    }
}

fn write_line(writer: &mut impl Write, value: &Value) -> Result<(), CliError> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
    writeln!(writer, "{encoded}")
        .and_then(|_| writer.flush())
        .map_err(|e| CliError::toolchain(format!("stdout write failed: {e}")))
}
