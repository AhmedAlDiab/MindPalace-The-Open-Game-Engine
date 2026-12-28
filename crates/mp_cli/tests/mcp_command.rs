//! Integration tests for `mp mcp --tools`, CLI parity, and JSON-RPC 2.0 stdio calls.

use std::io::Write;
use std::process::{Command, Stdio};

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

#[test]
fn mcp_tools_matches_capabilities_and_budget() {
    let tools_out = Command::new(mp())
        .args(["mcp", "--tools"])
        .output()
        .unwrap();
    assert!(tools_out.status.success());
    let tools_text = String::from_utf8(tools_out.stdout)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        tools_text.len() <= 8_192,
        "schema {} B > 8,192 B",
        tools_text.len()
    );
    let tools: Vec<serde_json::Value> = serde_json::from_str(&tools_text).unwrap();
    let tool_names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();

    let caps_out = Command::new(mp())
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    assert!(caps_out.status.success());
    let caps: serde_json::Value = serde_json::from_slice(&caps_out.stdout).unwrap();
    let cap_tools: Vec<&str> = caps["mcp_tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(tool_names, cap_tools);

    let cap_cmds: Vec<&str> = caps["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for (tool, cmd) in [
        ("mp_budget", "budget"),
        ("mp_check", "check"),
        ("mp_diff", "diff"),
        ("mp_perceive", "perceive"),
        ("mp_playtest", "playtest"),
        ("mp_scene_patch", "scene patch"),
        ("mp_schema", "schema digest"),
        ("mp_sim", "sim"),
        ("mp_snap", "snap"),
        ("mp_validate", "validate"),
    ] {
        assert!(tool_names.contains(&tool), "missing MCP tool {tool}");
        assert!(cap_cmds.contains(&cmd), "missing CLI command {cmd}");
    }
}

#[test]
fn mcp_stdio_handles_initialize_list_and_tool_call() {
    let mut child = Command::new(mp())
        .args(["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let reqs = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mp_schema","arguments":{"component":"Transform"}}}"#,
    ]
    .join("\n")
        + "\n";
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "mp");
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 12);
    assert_eq!(lines[2]["id"], 3);
    assert_eq!(lines[2]["result"]["isError"], false);
    let body: serde_json::Value =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["component"], "Transform");
}

#[test]
fn mcp_snap_forwards_query_and_defaults_to_server_root() {
    let dir = std::env::temp_dir().join(format!("mp-mcp-query-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{"version":1,"name":"q","canvas":{"width":200,"height":200},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":100.0,"y":100.0},"ShapeSdf":{"shape":"circle","size":[40.0,40.0],"fill":[1.0,0.0,0.0,1.0]}}}]}"#,
    )
    .unwrap();
    let mut child = Command::new(mp())
        .args(["mcp", dir.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let reqs = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mp_snap","arguments":{"query":"hero inside_canvas"}}}"#,
    ]
    .join("\n")
        + "\n";
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[1]["result"]["isError"], false, "{}", lines[1]);
    let body: serde_json::Value =
        serde_json::from_str(lines[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_tools_carry_explicit_safety_annotations_within_ceiling() {
    let tools_out = Command::new(mp())
        .args(["mcp", "--tools"])
        .output()
        .unwrap();
    assert!(tools_out.status.success());
    let tools_text = String::from_utf8(tools_out.stdout)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        tools_text.len() <= 8_192,
        "schema {} B > 8,192 B",
        tools_text.len()
    );
    let tools: Vec<serde_json::Value> = serde_json::from_str(&tools_text).unwrap();
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        let ann = tool["annotations"]
            .as_object()
            .unwrap_or_else(|| panic!("{name} missing annotations"));
        let read_only = ann["readOnlyHint"]
            .as_bool()
            .unwrap_or_else(|| panic!("{name} missing readOnlyHint bool"));
        assert!(
            ann["destructiveHint"].is_boolean(),
            "{name} missing destructiveHint bool"
        );
        if name == "mp_scene_patch" {
            assert!(!read_only, "mp_scene_patch must be readOnlyHint: false");
        } else {
            assert!(read_only, "{name} must be readOnlyHint: true");
        }
    }
}

fn make_patch_scene(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, Vec<u8>) {
    let dir = std::env::temp_dir().join(format!("mp-mcp-mode-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    let scene = dir.join("scenes/main.scene.json");
    let bytes =
        br#"{"version":1,"name":"m","canvas":{"width":200,"height":200},"root_entities":[]}"#
            .to_vec();
    std::fs::write(&scene, &bytes).unwrap();
    (dir, scene, bytes)
}

#[test]
fn mcp_mode_strict_and_read_only_reject_mutating_calls_without_touching_disk() {
    for flag in [vec!["--read-only"], vec!["--mode", "strict"]] {
        let (dir, scene, original) = make_patch_scene(flag[0].trim_start_matches('-'));
        let mut args = vec!["mcp", dir.to_str().unwrap()];
        args.extend(flag.iter().copied());
        let mut child = Command::new(mp())
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "mp_scene_patch",
                "arguments": {
                    "path": scene.to_str().unwrap(),
                    "patch": [{"op": "replace", "path": "/name", "value": "hacked"}]
                }
            }
        });
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(format!("{req}\n").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(5), "flag={flag:?}");
        let resp: serde_json::Value =
            serde_json::from_str(String::from_utf8(out.stdout).unwrap().trim()).unwrap();
        assert_eq!(resp["error"]["data"]["error_code"], "read_only_violation");
        assert_eq!(std::fs::read(&scene).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn mcp_mode_cautious_blocks_writes_but_allows_dry_run() {
    let (dir, scene, original) = make_patch_scene("cautious");
    let mut child = Command::new(mp())
        .args(["mcp", dir.to_str().unwrap(), "--mode", "cautious"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req1 = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "mp_scene_patch", "arguments": {
            "path": scene.to_str().unwrap(),
            "patch": [{"op": "replace", "path": "/name", "value": "blocked"}]
        }}
    });
    let req2 = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "mp_scene_patch", "arguments": {
            "path": scene.to_str().unwrap(),
            "patch": [{"op": "replace", "path": "/name", "value": "preview"}],
            "dry_run": true
        }}
    });
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{req1}\n{req2}\n").as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        lines[0]["error"]["data"]["error_code"],
        "read_only_violation"
    );
    assert_eq!(lines[1]["result"]["isError"], false, "{}", lines[1]);
    assert_eq!(std::fs::read(&scene).unwrap(), original);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_mode_open_allows_mutating_calls() {
    let (dir, scene, _original) = make_patch_scene("open");
    let mut child = Command::new(mp())
        .args(["mcp", dir.to_str().unwrap(), "--mode", "open"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "mp_scene_patch", "arguments": {
            "path": scene.to_str().unwrap(),
            "patch": [{"op": "replace", "path": "/name", "value": "updated"}]
        }}
    });
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{req}\n").as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let resp: serde_json::Value =
        serde_json::from_str(String::from_utf8(out.stdout).unwrap().trim()).unwrap();
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let updated: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&scene).unwrap()).unwrap();
    assert_eq!(updated["name"], "updated");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_configure_emits_exact_configs_for_all_four_clients() {
    let dir = std::env::temp_dir().join(format!("mp-mcp-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    for (client, expected_rel, fmt) in [
        ("claude", ".mcp.json", "json"),
        ("cursor", ".cursor/mcp.json", "json"),
        ("codex", ".codex/config.toml", "toml"),
        ("opencode", "opencode.json", "json"),
    ] {
        let dry = Command::new(mp())
            .args([
                "mcp",
                "configure",
                client,
                "--dry-run",
                "--project",
                "mygame",
                "--mode",
                "cautious",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(dry.status.code(), Some(0), "client={client}");
        let j: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
        assert_eq!(j["ok"], true);
        assert_eq!(j["client"], client);
        assert_eq!(j["dry_run"], true);
        assert_eq!(j["format"], fmt);
        let content = j["content"].as_str().unwrap();
        assert!(content.contains("mygame"), "{client}: {content}");
        assert!(content.contains("cautious"), "{client}: {content}");

        if fmt == "json" {
            let parsed: serde_json::Value = serde_json::from_str(content).unwrap();
            if client == "opencode" {
                assert_eq!(parsed["mcp"]["mindpalace"]["type"], "local");
            } else {
                assert_eq!(parsed["mcpServers"]["mindpalace"]["command"], "mp");
            }
        } else {
            assert!(content.contains("[mcp_servers.mindpalace]"));
            assert!(content.contains("command = \"mp\""));
        }

        let wrote = Command::new(mp())
            .args([
                "mcp",
                "configure",
                client,
                "--project",
                dir.to_str().unwrap(),
                "--mode",
                "strict",
            ])
            .output()
            .unwrap();
        assert_eq!(wrote.status.code(), Some(0), "write client={client}");
        assert!(dir.join(expected_rel).is_file(), "missing {expected_rel}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_read_only_and_strict_allow_mp_budget_and_mp_diff() {
    let dir = std::env::temp_dir().join(format!("mp-mcp-bd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let img = dir.join("assets/a.png");
    std::fs::write(&img, b"fake").unwrap();

    for flag in [vec!["--read-only"], vec!["--mode", "strict"]] {
        let mut args = vec!["mcp", dir.to_str().unwrap()];
        args.extend(flag.iter().copied());
        let mut child = Command::new(mp())
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reqs = [
            serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "mp_budget", "arguments": { "path": dir.to_str().unwrap() } }
            }),
            serde_json::json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "mp_diff", "arguments": { "a": img.to_str().unwrap(), "b": img.to_str().unwrap() } }
            }),
        ]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n")
            + "\n";
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(reqs.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag:?}");
        let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["result"]["isError"], false, "budget={}", lines[0]);
        assert!(
            lines[1].get("error").is_none(),
            "diff blocked by policy: {}",
            lines[1]
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
