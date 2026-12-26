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
    assert_eq!(value["schema_digest"]["bytes"], 2025);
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
    assert_eq!(value["limits"]["max_diagnostic_ticks"], 20_000);
}

#[test]
fn help_search_ranks_deterministically_and_preserves_clap_help() {
    let out = Command::new(mp())
        .args(["help", "search", "atlas", "--limit", "3", "--json"])
        .output()
        .expect("run mp help search");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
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
