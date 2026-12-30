use std::cmp::Reverse;

use crate::command_catalog::{COMMAND_CATALOG, CommandMeta};

use super::score_command;

fn rank(query: &str) -> Vec<(u32, &'static CommandMeta)> {
    let q = query.to_ascii_lowercase();
    let tokens: Vec<&str> = q
        .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == ':')
        .filter(|t| !t.is_empty())
        .collect();
    let mut ranked: Vec<(u32, &CommandMeta)> = COMMAND_CATALOG
        .iter()
        .filter_map(|m| {
            let s = score_command(m, &q, &tokens);
            (s > 0).then_some((s, m))
        })
        .collect();
    ranked.sort_by_key(|(s, m)| (Reverse(*s), m.name));
    ranked
}

#[test]
fn snap_query_ranks_snap_command_first() {
    let ranked = rank("snap");
    assert!(!ranked.is_empty());
    assert_eq!(ranked[0].1.name, "snap");
    assert!(ranked[0].0 >= 10_000);
}

#[test]
fn graph_query_ranks_graph_commands_ahead_of_description_mentions() {
    let ranked = rank("graph");
    assert!(!ranked.is_empty());
    assert!(
        ranked[0].1.name.starts_with("graph"),
        "expected graph command first, got {}",
        ranked[0].1.name
    );
    assert!(ranked[0].0 >= 1_000);
}

#[test]
fn exact_match_outranks_substring_and_keyword_tiers() {
    let exact = COMMAND_CATALOG
        .iter()
        .find(|m| m.name == "snap")
        .expect("snap in catalog");
    let desc_only = CommandMeta {
        name: "other",
        args: "--json",
        purpose: "mentions snap in description",
        keywords: &[],
        exit_codes: &[0],
        reference: "",
    };
    let s_exact = score_command(exact, "snap", &["snap"]);
    let s_desc = score_command(&desc_only, "snap", &["snap"]);
    assert!(s_exact > s_desc);
    assert!(s_exact >= 10_000);
    assert!(s_desc < 100);
}
