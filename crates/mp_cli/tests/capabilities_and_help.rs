//! Integration tests for `mp capabilities` and `mp help search`.

use std::process::Command;

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

#[test]
fn capabilities_json_is_complete_bounded_and_sorted() {
    let out = Command::new(mp())
        .args(["capabilities", "--json"])
        .output()
        .expect("run mp capabilities --json");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stdout.len() < 32 * 1024,
        "capabilities JSON {} B exceeds 32 KB cap",
        out.stdout.len()
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(value["ok"], true);
    assert_eq!(value["command"], "capabilities");
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["schema_digest"]["bytes"], 2047);
    assert_eq!(value["schema_digest"]["max_bytes"], 2048);
    assert_eq!(value["schema_3d_digest"]["bytes"], 569);
    assert_eq!(value["schema_3d_digest"]["max_bytes"], 1024);

    let commands = value["commands"].as_array().expect("commands array");
    let names: Vec<&str> = commands
        .iter()
        .map(|c| c["name"].as_str().expect("command name"))
        .collect();
    let mut sorted_names = names.clone();
    sorted_names.sort_unstable();
    assert_eq!(names, sorted_names, "commands must be sorted");
    assert!(names.contains(&"capabilities"));
    assert!(names.contains(&"snap"));
    assert!(names.contains(&"bake mesh"));

    let codes: Vec<&str> = value["error_codes"]
        .as_array()
        .expect("error_codes array")
        .iter()
        .map(|c| c.as_str().expect("error code"))
        .collect();
    let mut sorted_codes = codes.clone();
    sorted_codes.sort_unstable();
    assert_eq!(codes, sorted_codes, "error_codes must be sorted");
    assert!(codes.contains(&"REV_MISMATCH"));
    assert!(codes.contains(&"NO_UNDO_SNAPSHOT"));
    assert!(codes.contains(&"CORRUPT_UNDO_SNAPSHOT"));
    assert!(codes.contains(&"EMPTY_ATLAS_FRAME"));
    assert!(codes.contains(&"MISSING_ASSET"));
    assert!(codes.contains(&"INVALID_PATCH_POINTER"));
    assert!(codes.contains(&"UNKNOWN_COMPONENT"));
    assert!(codes.contains(&"UNREADABLE_ASSET"));
    assert_eq!(value["limits"]["max_diagnostic_ticks"], 20_000);

    for args in [
        &["schema", "digest", "--json"][..],
        &["schema", "digest", "--3d", "--json"][..],
    ] {
        let digest_out = Command::new(mp())
            .args(args)
            .output()
            .expect("run mp schema digest");
        assert!(
            digest_out.status.success(),
            "{}",
            String::from_utf8_lossy(&digest_out.stderr)
        );
        assert!(
            digest_out.stdout.len() <= mp_runtime::json_budget::STDOUT_JSON_CAP_BYTES,
            "{args:?} stdout {} B exceeds cap",
            digest_out.stdout.len()
        );
        let parsed: serde_json::Value =
            serde_json::from_slice(&digest_out.stdout).expect("valid digest JSON");
        assert_eq!(parsed["ok"], true);
    }
}

#[test]
fn capabilities_covers_all_commands_components_widgets_and_luau_verbs() {
    let out = Command::new(mp())
        .args(["capabilities", "--json"])
        .output()
        .expect("run mp capabilities --json");
    assert!(out.status.success());
    assert!(out.stdout.len() < 32 * 1024);
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");

    // 1. Every dispatched top-level CLI command appears in capabilities.
    let help = Command::new(mp())
        .arg("--help")
        .output()
        .expect("mp --help");
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    let cap_names: std::collections::BTreeSet<&str> = value["commands"]
        .as_array()
        .expect("commands array")
        .iter()
        .filter_map(|c| c["name"].as_str())
        .map(|n| n.split_whitespace().next().unwrap_or(n))
        .collect();
    let mut in_commands = false;
    for line in help_text.lines() {
        if line.trim() == "Commands:" {
            in_commands = true;
            continue;
        }
        if !in_commands {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(cmd) = trimmed.split_whitespace().next()
            && cmd != "help"
        {
            assert!(
                cap_names.contains(cmd),
                "top-level CLI command `{cmd}` missing from capabilities --json"
            );
        }
    }

    // 2. Every Component in scene schema appears in capabilities["components"].
    let schema = mp_tools::scene_schema_value();
    let defs = schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .unwrap();
    let mut expected_components: Vec<String> = defs["Components"]["properties"]
        .as_object()
        .expect("Components.properties")
        .keys()
        .cloned()
        .collect();
    expected_components.sort_unstable();
    let got_components: Vec<String> = value["components"]
        .as_array()
        .expect("components array")
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(got_components, expected_components);

    // 3. Every WidgetDef variant appears in capabilities["widgets"].
    let got_widgets: Vec<String> = value["widgets"]
        .as_array()
        .expect("widgets array")
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(!got_widgets.is_empty(), "widgets array must not be empty");
    let mut sorted_widgets = got_widgets.clone();
    sorted_widgets.sort_unstable();
    assert_eq!(got_widgets, sorted_widgets);
    for expected in [
        "stack", "text", "button", "toggle", "slider", "scroll", "image", "modal",
    ] {
        assert!(
            got_widgets.iter().any(|w| w == expected),
            "widget `{expected}` missing from capabilities: {got_widgets:?}"
        );
    }

    // 4. Every Luau verb in MP_API_DECLARATION appears verbatim in capabilities["luau_verbs"].
    let normalized_decl = mp_script::MP_API_DECLARATION.replace("\r\n", "\n");
    let (_, after_open) = normalized_decl
        .split_once("local mp: {\n")
        .expect("MP_API_DECLARATION opening block");
    let (body, _) = after_open
        .split_once("\n} = nil :: any")
        .expect("MP_API_DECLARATION closing block");
    let mut expected_verbs = Vec::new();
    for line in body.lines() {
        let rest = line
            .strip_prefix("    ")
            .unwrap_or_else(|| panic!("unexpected indent in MP_API_DECLARATION line: {line:?}"));
        let (name, sig) = rest
            .split_once(": ")
            .unwrap_or_else(|| panic!("unexpected MP_API_DECLARATION line: {line:?}"));
        assert!(
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "invalid verb name in MP_API_DECLARATION: {name:?}"
        );
        assert!(
            sig.starts_with('('),
            "expected function signature for `{name}` in MP_API_DECLARATION: {sig:?}"
        );
        expected_verbs.push(name.to_owned());
    }
    expected_verbs.sort_unstable();
    expected_verbs.dedup();
    let got_verbs: Vec<String> = value["luau_verbs"]
        .as_array()
        .expect("luau_verbs array")
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(got_verbs, expected_verbs);
    for verb in &got_verbs {
        let needle = format!("    {verb}: (");
        assert!(
            normalized_decl.contains(&needle),
            "reported verb `{verb}` missing from MP_API_DECLARATION"
        );
    }
}

#[test]
fn help_search_ranks_deterministically_and_preserves_clap_help() {
    let out = Command::new(mp())
        .args(["help", "search", "atlas", "--limit", "3", "--json"])
        .output()
        .expect("run mp help search");
    let out_second = Command::new(mp())
        .args(["help", "search", "atlas", "--limit", "3", "--json"])
        .output()
        .expect("run mp help search second time");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out_second.status.success(),
        "{}",
        String::from_utf8_lossy(&out_second.stderr)
    );
    assert_eq!(
        out.stdout, out_second.stdout,
        "mp help search output must be deterministic across runs"
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(value["ok"], true);
    assert_eq!(value["command"], "help search");
    assert_eq!(value["limit"], 3);
    let results = value["results"].as_array().expect("results array");
    assert!(!results.is_empty() && results.len() <= 3);
    assert_eq!(results[0]["command"], "bake atlas");
    assert_eq!(
        results[0]["reference"],
        ".agents/skills/mindpalace/references/scene-and-ui.md"
    );

    for args in [
        &["help", "search", "   ", "--json"][..],
        &["help", "search", "atlas", "--limit", "0", "--json"][..],
    ] {
        let bad = Command::new(mp()).args(args).output().expect("bad search");
        assert_eq!(bad.status.code(), Some(1), "expected exit 1 for {args:?}");
        let err: serde_json::Value = serde_json::from_slice(&bad.stdout).expect("single JSON");
        assert_eq!(err["ok"], false);
        assert_eq!(err["exit_code"], 1);
    }

    for args in [
        &["help"][..],
        &["--help"][..],
        &["help", "sim"][..],
        &["help", "scene"][..],
        &["help", "scene", "patch"][..],
    ] {
        let help = Command::new(mp())
            .args(args)
            .output()
            .expect("help fallback");
        assert!(
            help.status.success(),
            "help failed for {args:?}: {}",
            String::from_utf8_lossy(&help.stderr)
        );
        assert!(!help.stdout.is_empty(), "empty help stdout for {args:?}");
    }
}
