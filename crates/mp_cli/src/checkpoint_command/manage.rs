//! Checkpoint listing, deletion, and retention pruning (`mp checkpoint list|delete|prune`).

use std::fs;
use std::path::Path;

use serde_json::json;

use super::{checkpoint_dir, checkpoints_dir, load_manifest, validate_id};
use crate::CliError;

fn ensure_contained(base: &Path, target: &Path, id: &str) -> Result<(), CliError> {
    let meta = fs::symlink_metadata(target)
        .map_err(|_| CliError::asset(format!("checkpoint `{id}` not found")))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(CliError::validation(format!(
            "checkpoint `{id}` is not a real directory inside .mp/checkpoints/"
        )));
    }
    let canon_base = fs::canonicalize(base)
        .map_err(|e| CliError::asset(format!("could not resolve checkpoints dir: {e}")))?;
    let canon_target = fs::canonicalize(target)
        .map_err(|e| CliError::asset(format!("could not resolve checkpoint `{id}`: {e}")))?;
    if !canon_target.starts_with(&canon_base) || canon_target == canon_base {
        return Err(CliError::validation(format!(
            "checkpoint `{id}` escapes .mp/checkpoints/"
        )));
    }
    Ok(())
}

pub(crate) fn run_list(path: &Path, json_output: bool) -> Result<u8, CliError> {
    let dir = checkpoints_dir(path);
    let mut items = Vec::new();
    if dir.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(&dir)
            .map_err(|e| CliError::asset(e.to_string()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".tmp") || n.ends_with(".old"))
            {
                continue;
            }
            if p.is_dir()
                && let Ok(manifest) = load_manifest(&p)
            {
                items.push(json!({
                    "id": manifest.id,
                    "file_count": manifest.files.len(),
                }));
            }
        }
    }
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint list",
            "checkpoints": items,
        }));
    } else {
        println!("{} checkpoint(s)", items.len());
    }
    Ok(0)
}

pub(crate) fn run_delete(id: &str, path: &Path, json_output: bool) -> Result<u8, CliError> {
    let base = checkpoints_dir(path);
    let target = checkpoint_dir(path, id)?;
    ensure_contained(&base, &target, id)?;
    fs::remove_dir_all(&target).map_err(|e| CliError::asset(e.to_string()))?;
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint delete",
            "id": id,
            "deleted": true,
        }));
    } else {
        println!("deleted checkpoint `{id}`");
    }
    Ok(0)
}

pub(crate) fn run_prune(keep: usize, path: &Path, json_output: bool) -> Result<u8, CliError> {
    let base = checkpoints_dir(path);
    let mut found = Vec::new();
    if base.is_dir() {
        let entries = fs::read_dir(&base).map_err(|e| CliError::asset(e.to_string()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if validate_id(name).is_err() {
                continue;
            }
            if let Ok(manifest) = load_manifest(&p)
                && manifest.id == name
            {
                found.push((manifest.created_seq, manifest.id, p));
            }
        }
    }
    // Sort newest first by (created_seq, id) descending.
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let mut kept = Vec::new();
    let mut deleted = Vec::new();
    for (idx, (_, id, dir)) in found.into_iter().enumerate() {
        if idx < keep {
            kept.push(id);
        } else {
            ensure_contained(&base, &dir, &id)?;
            fs::remove_dir_all(&dir).map_err(|e| CliError::asset(e.to_string()))?;
            deleted.push(id);
        }
    }
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint prune",
            "keep": keep,
            "kept": kept,
            "deleted": deleted,
        }));
    } else {
        println!(
            "pruned checkpoints: kept {}, deleted {}",
            kept.len(),
            deleted.len()
        );
    }
    Ok(0)
}
