//! `mp help search`: deterministic ranked command discovery over `COMMAND_CATALOG`,
//! plus standard clap help fallback for `mp help [SUBCOMMAND...]`.

use std::cmp::Reverse;

use serde_json::{Value, json};

use crate::CliError;
use crate::command_catalog::{COMMAND_CATALOG, CommandMeta};

pub(crate) fn run_search(
    phrase: &str,
    limit: usize,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let trimmed = phrase.trim();
    if trimmed.is_empty() {
        return Err(CliError::validation("help search phrase must not be empty"));
    }
    if limit == 0 {
        return Err(CliError::validation("--limit must be at least 1"));
    }
    let query_lc = trimmed.to_ascii_lowercase();
    let tokens: Vec<&str> = query_lc
        .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == ':')
        .filter(|tok| !tok.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err(CliError::validation("help search phrase must not be empty"));
    }

    let mut ranked: Vec<(u32, &CommandMeta)> = COMMAND_CATALOG
        .iter()
        .filter_map(|meta| {
            let score = score_command(meta, &query_lc, &tokens);
            (score > 0).then_some((score, meta))
        })
        .collect();
    ranked.sort_by_key(|(score, meta)| (Reverse(*score), meta.name));

    let total_matches = ranked.len();
    let results: Vec<Value> = ranked
        .into_iter()
        .take(limit)
        .map(|(score, meta)| {
            json!({
                "args": meta.args,
                "command": meta.name,
                "exit_codes": meta.exit_codes,
                "purpose": meta.purpose,
                "reference": meta.reference,
                "score": score,
            })
        })
        .collect();

    if json_output {
        crate::print_json_with(
            &json!({
                "command": "help search",
                "limit": limit,
                "ok": true,
                "query": trimmed,
                "results": results,
                "total_matches": total_matches,
            }),
            verbose,
        );
    } else if results.is_empty() {
        println!("no commands matched `{trimmed}`");
    } else {
        for item in &results {
            println!(
                "mp {} {} — {} ({})",
                item["command"].as_str().unwrap_or(""),
                item["args"].as_str().unwrap_or(""),
                item["purpose"].as_str().unwrap_or(""),
                item["reference"].as_str().unwrap_or("")
            );
        }
    }
    Ok(0)
}

fn score_command(meta: &CommandMeta, query_lc: &str, tokens: &[&str]) -> u32 {
    let name_lc = meta.name.to_ascii_lowercase();
    let args_lc = meta.args.to_ascii_lowercase();
    let purpose_lc = meta.purpose.to_ascii_lowercase();
    let ref_lc = meta.reference.to_ascii_lowercase();

    let name_words: Vec<&str> = name_lc.split_whitespace().collect();
    let exact_name = name_lc == query_lc;
    let name_match = !exact_name
        && (name_lc.starts_with(query_lc)
            || name_lc.contains(query_lc)
            || tokens.iter().any(|tok| name_words.contains(tok)));
    let kw_match = meta
        .keywords
        .iter()
        .any(|kw| *kw == query_lc || tokens.contains(kw));
    let text_match = tokens
        .iter()
        .any(|tok| args_lc.contains(tok) || purpose_lc.contains(tok) || ref_lc.contains(tok));

    if !exact_name && !name_match && !kw_match && !text_match {
        return 0;
    }

    let tier_base = if exact_name {
        10_000
    } else if name_match {
        1_000
    } else if kw_match {
        100
    } else {
        1
    };

    let mut bonus = 0u32;
    if name_lc.starts_with(query_lc) {
        bonus += 40;
    }
    for &tok in tokens {
        if name_words.contains(&tok) {
            bonus += 30;
        }
        if meta.keywords.contains(&tok) {
            bonus += 20;
        }
        if name_lc.contains(tok) || args_lc.contains(tok) {
            bonus += 12;
        }
        if purpose_lc.contains(tok) || ref_lc.contains(tok) {
            bonus += 6;
        }
    }
    tier_base + bonus
}

/// Print standard clap help for the root command or a nested subcommand path.
pub(crate) fn run_topic(mut cmd: clap::Command, topic: &[String]) -> Result<u8, CliError> {
    if topic.is_empty() {
        cmd.print_help()
            .map_err(|error| CliError::toolchain(format!("failed to print help: {error}")))?;
        println!();
        return Ok(0);
    }
    let mut current = &mut cmd;
    for part in topic {
        match current.find_subcommand_mut(part) {
            Some(sub) => current = sub,
            None => {
                return Err(CliError::validation(format!(
                    "unknown subcommand `{}` (try `mp help search \"{}\"`)",
                    topic.join(" "),
                    topic.join(" ")
                )));
            }
        }
    }
    current
        .print_help()
        .map_err(|error| CliError::toolchain(format!("failed to print help: {error}")))?;
    println!();
    Ok(0)
}

#[cfg(test)]
#[path = "help_command_tests.rs"]
mod tests;
