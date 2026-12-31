//! `mp diff`: compare two canonical state dumps.
//!
//! Canonical state JSON is 26–70 KB per dump, so agents must never have to read
//! two of them side by side. This command prints the first differing JSON
//! pointers with brief expected/actual values plus the exact total, and exits
//! `3` (divergence) when the documents differ.

use std::path::Path;

use mp_runtime::state_diff::{DEFAULT_DIFF_LIMIT, diff_state_json};
use serde_json::json;

use crate::{CliError, EXIT_DIVERGENCE, print_json_with};

#[path = "scene_diff.rs"]
mod scene_diff;

/// Compare `a` and `b` and report the first `limit` differences.
pub fn cmd_diff(
    a: &Path,
    b: &Path,
    json_output: bool,
    limit: Option<usize>,
    verbose: bool,
) -> Result<u8, CliError> {
    let left = read_state(a)?;
    let right = read_state(b)?;
    let limit = limit.unwrap_or(DEFAULT_DIFF_LIMIT).max(1);
    if let Some(scene_diff) = scene_diff::try_diff_scenes(&left, &right, limit) {
        if json_output {
            let mut report = scene_diff.to_json(&a.display().to_string(), &b.display().to_string());
            if !scene_diff.is_empty() {
                crate::failure_fields(&mut report, EXIT_DIVERGENCE, "scene files differ");
            }
            print_json_with(&report, verbose);
        } else {
            scene_diff.print_text();
        }
        return Ok(if scene_diff.is_empty() {
            0
        } else {
            EXIT_DIVERGENCE
        });
    }
    let diff = diff_state_json(&left, &right, limit).map_err(|error| {
        CliError::validation(format!("could not parse canonical state: {error}"))
    })?;

    if json_output {
        let mut report = diff.to_json(&a.display().to_string(), &b.display().to_string());
        if !diff.is_empty() {
            crate::failure_fields(&mut report, EXIT_DIVERGENCE, "canonical state dumps differ");
        }
        print_json_with(&report, verbose);
    } else {
        println!("total mismatches: {}", diff.total);
        for entry in &diff.first {
            println!(
                "  {}  expected: {}  actual: {}",
                entry.path,
                compact(&entry.expected),
                compact(&entry.actual)
            );
        }
        if diff.truncated {
            println!(
                "  … {} more (raise --limit or diff a subtree)",
                diff.total - diff.first.len()
            );
        }
    }
    Ok(if diff.is_empty() { 0 } else { EXIT_DIVERGENCE })
}

/// Read one dump, reporting which file failed.
fn read_state(path: &Path) -> Result<String, CliError> {
    std::fs::read_to_string(path)
        .map_err(|error| CliError::asset(format!("could not read {}: {error}", path.display())))
}

/// One-line value rendering for the text mode.
fn compact(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| json!(null).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str, body: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mp-diff-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn identical_dumps_exit_zero() {
        let a = fixture("same-a", r#"{"tick":1}"#);
        let b = fixture("same-b", r#"{"tick":1}"#);
        assert_eq!(cmd_diff(&a, &b, false, None, false).unwrap(), 0);
        let _ = std::fs::remove_dir_all(a.parent().unwrap());
        let _ = std::fs::remove_dir_all(b.parent().unwrap());
    }

    #[test]
    fn divergent_dumps_exit_three() {
        let a = fixture("diff-a", r#"{"tick":1}"#);
        let b = fixture("diff-b", r#"{"tick":2}"#);
        assert_eq!(
            cmd_diff(&a, &b, true, Some(4), false).unwrap(),
            EXIT_DIVERGENCE
        );
        let _ = std::fs::remove_dir_all(a.parent().unwrap());
        let _ = std::fs::remove_dir_all(b.parent().unwrap());
    }

    #[test]
    fn missing_file_is_an_asset_error() {
        let error = cmd_diff(
            Path::new("does-not-exist-a.json"),
            Path::new("does-not-exist-b.json"),
            false,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, crate::EXIT_ASSET);
    }
}
