//! `mp mcp configure <claude|cursor|codex|opencode>` client config emitter.

use std::path::{Path, PathBuf};

use clap::ValueEnum;
use serde_json::{Value, json};

use super::McpMode;
use crate::CliError;

/// Supported MCP client configuration formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum McpClient {
    Claude,
    Cursor,
    Codex,
    Opencode,
}

impl McpClient {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Cursor => "cursor",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
        }
    }

    pub(crate) fn default_rel_path(self) -> &'static str {
        match self {
            Self::Claude => ".mcp.json",
            Self::Cursor => ".cursor/mcp.json",
            Self::Codex => ".codex/config.toml",
            Self::Opencode => "opencode.json",
        }
    }
}

/// Options for `mp mcp configure`.
pub(crate) struct ConfigureOptions<'a> {
    pub(crate) client: McpClient,
    pub(crate) dry_run: bool,
    pub(crate) project: Option<&'a Path>,
    pub(crate) mode: Option<McpMode>,
    pub(crate) out: Option<&'a Path>,
    pub(crate) json_output: bool,
}

pub(crate) fn run(opts: ConfigureOptions<'_>) -> Result<u8, CliError> {
    let project_root = opts.project.unwrap_or_else(|| Path::new("."));
    let args = build_mp_args(opts.project, opts.mode);
    let content = render_client_config(opts.client, &args);
    let target: PathBuf = match opts.out {
        Some(p) => p.to_path_buf(),
        None => project_root.join(opts.client.default_rel_path()),
    };

    if !opts.dry_run {
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                CliError::asset(format!("could not create {}: {e}", parent.display()))
            })?;
        }
        std::fs::write(&target, content.as_bytes())
            .map_err(|e| CliError::asset(format!("could not write {}: {e}", target.display())))?;
    }

    if opts.json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "mcp configure",
            "client": opts.client.as_str(),
            "dry_run": opts.dry_run,
            "path": target.display().to_string(),
            "format": if opts.client == McpClient::Codex { "toml" } else { "json" },
            "content": content,
        }));
    } else if opts.dry_run {
        print!("{content}");
    } else {
        println!(
            "wrote {} MCP config to {}",
            opts.client.as_str(),
            target.display()
        );
    }
    Ok(0)
}

pub(crate) fn build_mp_args(project: Option<&Path>, mode: Option<McpMode>) -> Vec<String> {
    let mut args = vec!["mcp".to_owned()];
    if let Some(proj) = project {
        args.push(proj.to_string_lossy().replace('\\', "/"));
    }
    if let Some(mode) = mode {
        args.push("--mode".to_owned());
        args.push(mode.as_str().to_owned());
    }
    args
}

pub(crate) fn render_client_config(client: McpClient, args: &[String]) -> String {
    match client {
        McpClient::Claude | McpClient::Cursor => {
            let doc: Value = json!({
                "mcpServers": {
                    "mindpalace": {
                        "command": "mp",
                        "args": args,
                    }
                }
            });
            format!(
                "{}\n",
                serde_json::to_string_pretty(&doc).expect("valid MCP JSON")
            )
        }
        McpClient::Codex => {
            let escaped_args: Vec<String> = args
                .iter()
                .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
                .collect();
            format!(
                "[mcp_servers.mindpalace]\ncommand = \"mp\"\nargs = [{}]\n",
                escaped_args.join(", ")
            )
        }
        McpClient::Opencode => {
            let mut command = Vec::with_capacity(args.len() + 1);
            command.push("mp".to_owned());
            command.extend(args.iter().cloned());
            let doc: Value = json!({
                "mcp": {
                    "mindpalace": {
                        "type": "local",
                        "command": command,
                        "enabled": true,
                    }
                }
            });
            format!(
                "{}\n",
                serde_json::to_string_pretty(&doc).expect("valid opencode JSON")
            )
        }
    }
}
