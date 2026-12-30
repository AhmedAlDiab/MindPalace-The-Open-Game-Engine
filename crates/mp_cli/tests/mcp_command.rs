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
        tools_text.len() <= 8_192 - 256,
        "schema {} B exceeds 7,936 B (256 B headroom lock)",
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
        ("mp_graph", "graph query"),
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
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 13);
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
        tools_text.len() <= 8_192 - 256,
        "schema {} B exceeds 7,936 B (256 B headroom lock)",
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
        if matches!(name, "mp_scene_patch" | "mp_playtest") {
            assert!(!read_only, "{name} must be readOnlyHint: false");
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
fn mcp_playtest_rejected_in_read_only_and_rejects_out_traversal() {
    let (dir, scene, _original) = make_patch_scene("playtest-contain");
    let mut ro = Command::new(mp())
        .args(["mcp", dir.to_str().unwrap(), "--mode", "cautious"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req_ro = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "mp_playtest", "arguments": {
            "path": scene.to_str().unwrap()
        }}
    });
    ro.stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{req_ro}\n").as_bytes())
        .unwrap();
    let out_ro = ro.wait_with_output().unwrap();
    assert_eq!(out_ro.status.code(), Some(0));
    let resp_ro: serde_json::Value =
        serde_json::from_str(String::from_utf8(out_ro.stdout).unwrap().trim()).unwrap();
    assert_eq!(
        resp_ro["error"]["data"]["error_code"], "read_only_violation",
        "{resp_ro}"
    );

    let mut open = Command::new(mp())
        .args(["mcp", dir.to_str().unwrap(), "--mode", "open"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req_esc = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "mp_playtest", "arguments": {
            "path": scene.to_str().unwrap(),
            "out": "../escape.png"
        }}
    });
    open.stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{req_esc}\n").as_bytes())
        .unwrap();
    let out_esc = open.wait_with_output().unwrap();
    assert_eq!(out_esc.status.code(), Some(0));
    let resp_esc: serde_json::Value =
        serde_json::from_str(String::from_utf8(out_esc.stdout).unwrap().trim()).unwrap();
    assert_eq!(resp_esc["result"]["isError"], true, "{resp_esc}");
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

#[test]
fn mcp_read_only_and_cautious_block_out_and_bare_snap_without_writing_disk() {
    let dir = std::env::temp_dir().join(format!("mp-mcp-ro-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    let canon = dir.canonicalize().unwrap();
    let scene = canon.join("scenes/main.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"ro","canvas":{"width":120,"height":120},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":60.0,"y":60.0},"ShapeSdf":{"shape":"circle","size":[30.0,30.0],"fill":[1.0,0.0,0.0,1.0]}}}]}"#,
    )
    .unwrap();
    let img = canon.join("a.png");
    std::fs::write(&img, b"fake").unwrap();

    for (tag, flag, expect_exit) in [
        ("ro", vec!["--read-only"], 5),
        ("strict", vec!["--mode", "strict"], 5),
        ("cautious", vec!["--mode", "cautious"], 0),
    ] {
        let diff_out = canon.join(format!("diff-{tag}.png"));
        let play_out = canon.join(format!("play-{tag}.png"));
        let snap_out = canon.join(format!("snap-{tag}.png"));
        let mut args = vec!["mcp", canon.to_str().unwrap()];
        args.extend(flag.iter().copied());
        let mut child = Command::new(mp())
            .current_dir(&canon)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reqs = [
            serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "mp_diff", "arguments": { "a": "a.png", "b": "a.png", "out": diff_out.file_name().unwrap().to_str().unwrap() } }
            }),
            serde_json::json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "mp_playtest", "arguments": { "path": ".", "out": play_out.file_name().unwrap().to_str().unwrap() } }
            }),
            serde_json::json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "mp_snap", "arguments": { "scene": ".", "out": snap_out.file_name().unwrap().to_str().unwrap(), "dom": true } }
            }),
            serde_json::json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": { "name": "mp_snap", "arguments": { "scene": "." } }
            }),
            serde_json::json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": { "name": "mp_snap", "arguments": { "scene": ".", "dom": true } }
            }),
        ]
        .iter()
        .map(ToString::to_string)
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
        assert_eq!(out.status.code(), Some(expect_exit), "tag={tag}");
        let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 5, "tag={tag}");
        for (idx, line) in lines.iter().enumerate().take(4) {
            assert_eq!(
                line["error"]["data"]["error_code"], "read_only_violation",
                "tag={tag} idx={idx}: {line}"
            );
        }
        assert_eq!(
            lines[4]["result"]["isError"], false,
            "dom snap: {}",
            lines[4]
        );
        assert!(!diff_out.exists(), "diff out must not exist");
        assert!(!play_out.exists(), "play out must not exist");
        assert!(!snap_out.exists(), "snap out must not exist");
        assert!(
            !canon.join("snap.png").exists(),
            "default snap.png must not exist"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_rejects_escaping_paths_and_flag_injection_before_dispatch() {
    let base = std::env::temp_dir().join(format!("mp-mcp-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("root");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let canon_root = root.canonicalize().unwrap();
    let canon_out = outside.canonicalize().unwrap();
    let outside_file = canon_out.join("secret.png");
    std::fs::write(&outside_file, b"nope").unwrap();

    let reqs = vec![
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"mp_validate","arguments":{"path":"../outside/secret.png"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mp_validate","arguments":{"path":outside_file.to_str().unwrap()}}}),
        serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mp_diff","arguments":{"a":"../outside/secret.png","b":"a.png"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mp_snap","arguments":{"scene":".","out":"../outside/evil.png"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"mp_playtest","arguments":{"path":".","from":"../outside/snap.json"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"mp_sim","arguments":{"path":".","input":"../outside/in.json"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"mp_scene_patch","arguments":{"path":"--allow-invalid","patch":[]}}}),
        serde_json::json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"mp_schema","arguments":{"component":"--help"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"mp_explain","arguments":{"code":"--help"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"mp_scene_patch","arguments":{"path":"a.json","patch":[],"expect_rev":"--allow-invalid"}}}),
    ];
    #[cfg(unix)]
    let reqs = {
        std::os::unix::fs::symlink(&outside_file, canon_root.join("escape_link.png")).unwrap();
        let mut reqs = reqs;
        reqs.push(serde_json::json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"mp_validate","arguments":{"path":"escape_link.png"}}}));
        reqs
    };

    let payload = reqs
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let mut child = Command::new(mp())
        .args(["mcp", canon_root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), reqs.len());
    for (idx, line) in lines.iter().enumerate() {
        assert_eq!(line["result"]["isError"], true, "idx={idx}: {line}");
        let body: serde_json::Value =
            serde_json::from_str(line["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let expected = if (6..=9).contains(&idx) {
            "FLAG_INJECTION"
        } else {
            "PATH_ESCAPE"
        };
        assert_eq!(body["error_code"], expected, "idx={idx}: {body}");
    }
    assert!(!canon_out.join("evil.png").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mcp_rejects_oversized_stdin_line_and_recovers() {
    let huge = format!("{{\"pad\":\"{}\"}}\n", "a".repeat(1_048_600));
    let follow = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n";
    let mut child = Command::new(mp())
        .args(["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(huge.as_bytes()).unwrap();
        stdin.write_all(follow.as_bytes()).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["error"]["code"], -32600);
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 13);
    let tools_len = serde_json::to_string_pretty(&lines[1]["result"]["tools"])
        .unwrap()
        .len();
    assert!(tools_len <= 8_192, "tools/list {tools_len} B > 8,192 B");
}
