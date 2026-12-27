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
        ("mp_check", "check"),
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
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 8);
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
