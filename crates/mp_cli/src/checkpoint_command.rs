//! `mp checkpoint save|restore|diff|list`: local project snapshots without touching `.git`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::CliError;

mod sha256;

const CHECKPOINTS_REL: &str = ".mp/checkpoints";
const MAX_ID_LEN: usize = 64;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    id: String,
    files: BTreeMap<String, String>,
}

/// Validate a checkpoint identifier against traversal and unsafe characters.
fn validate_id(id: &str) -> Result<(), CliError> {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return Err(CliError::validation(format!(
            "invalid checkpoint id `{id}`: must be 1..={MAX_ID_LEN} characters"
        )));
    }
    if id == "." || id == ".." || id.starts_with('.') || id.contains("..") {
        return Err(CliError::validation(format!(
            "invalid checkpoint id `{id}`: must not start with `.` or contain `..`"
        )));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        return Err(CliError::validation(format!(
            "invalid checkpoint id `{id}`: use only ASCII letters, digits, `-`, `_`, or `.`"
        )));
    }
    Ok(())
}

/// Ensure a manifest relative path stays strictly inside `root`.
fn safe_rel_path(rel: &str) -> Result<PathBuf, CliError> {
    if rel.is_empty() || rel.contains('\\') {
        return Err(CliError::validation(format!(
            "unsafe checkpoint manifest path `{rel}`"
        )));
    }
    let path = Path::new(rel);
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            _ => {
                return Err(CliError::validation(format!(
                    "unsafe checkpoint manifest path `{rel}`"
                )));
            }
        }
    }
    Ok(out)
}

fn checkpoints_dir(root: &Path) -> PathBuf {
    root.join(CHECKPOINTS_REL)
}

fn checkpoint_dir(root: &Path, id: &str) -> Result<PathBuf, CliError> {
    validate_id(id)?;
    Ok(checkpoints_dir(root).join(id))
}

fn is_baseline_file(name: &str) -> bool {
    name == "mindpalace.toml"
        || name.ends_with(".sha256")
        || (name.starts_with("baseline") && name.ends_with(".json"))
        || (name.starts_with("hashes") && name.ends_with(".json"))
}

fn collect_tracked_files(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, CliError> {
    let mut out = BTreeMap::new();
    let entries = fs::read_dir(root)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", root.display())))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_file() && is_baseline_file(&name) {
            let bytes = fs::read(&path)
                .map_err(|e| CliError::asset(format!("could not read {}: {e}", path.display())))?;
            out.insert(name, bytes);
        } else if meta.is_dir() && matches!(name.as_str(), "scenes" | "scripts" | "goldens") {
            walk_dir(root, &path, &mut out)?;
        }
    }
    Ok(out)
}

fn walk_dir(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), CliError> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_dir(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| CliError::validation(format!("path escaped project root: {e}")))?;
            let key = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = fs::read(&path)
                .map_err(|e| CliError::asset(format!("could not read {}: {e}", path.display())))?;
            out.insert(key, bytes);
        }
    }
    Ok(())
}

fn load_manifest(cp_dir: &Path) -> Result<Manifest, CliError> {
    let path = cp_dir.join("manifest.json");
    let raw = fs::read_to_string(&path).map_err(|e| {
        CliError::asset(format!(
            "checkpoint manifest {} missing: {e}",
            path.display()
        ))
    })?;
    serde_json::from_str(&raw)
        .map_err(|e| CliError::validation(format!("corrupt checkpoint manifest: {e}")))
}

pub(crate) fn run_save(id: &str, path: &Path, json_output: bool) -> Result<u8, CliError> {
    let cp_dir = checkpoint_dir(path, id)?;
    let files_dir = cp_dir.join("files");
    if cp_dir.exists() {
        fs::remove_dir_all(&cp_dir).map_err(|e| CliError::asset(e.to_string()))?;
    }
    fs::create_dir_all(&files_dir).map_err(|e| CliError::asset(e.to_string()))?;
    let tracked = collect_tracked_files(path)?;
    let mut hashes = BTreeMap::new();
    for (rel, bytes) in &tracked {
        let safe = safe_rel_path(rel)?;
        let dst = files_dir.join(safe);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| CliError::asset(e.to_string()))?;
        }
        fs::write(&dst, bytes).map_err(|e| CliError::asset(e.to_string()))?;
        hashes.insert(rel.clone(), sha256::hex(bytes));
    }
    let manifest = Manifest {
        version: 1,
        id: id.to_owned(),
        files: hashes,
    };
    let encoded = serde_json::to_string_pretty(&manifest)
        .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
    fs::write(cp_dir.join("manifest.json"), format!("{encoded}\n"))
        .map_err(|e| CliError::asset(e.to_string()))?;
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint save",
            "id": id,
            "file_count": manifest.files.len(),
            "files": manifest.files,
        }));
    } else {
        println!("saved checkpoint `{id}` ({} files)", manifest.files.len());
    }
    Ok(0)
}

pub(crate) fn run_restore(id: &str, path: &Path, json_output: bool) -> Result<u8, CliError> {
    let cp_dir = checkpoint_dir(path, id)?;
    let manifest = load_manifest(&cp_dir)?;
    let files_dir = cp_dir.join("files");
    for rel in manifest.files.keys() {
        let _ = safe_rel_path(rel)?;
    }
    let current = collect_tracked_files(path)?;
    let mut removed = Vec::new();
    for rel in current.keys() {
        if !manifest.files.contains_key(rel) {
            let target = path.join(safe_rel_path(rel)?);
            let _ = fs::remove_file(&target);
            removed.push(rel.clone());
        }
    }
    for rel in manifest.files.keys() {
        let safe = safe_rel_path(rel)?;
        let src = files_dir.join(&safe);
        let dst = path.join(&safe);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| CliError::asset(e.to_string()))?;
        }
        let bytes = fs::read(&src).map_err(|e| {
            CliError::asset(format!("checkpoint file {} missing: {e}", src.display()))
        })?;
        fs::write(&dst, bytes).map_err(|e| CliError::asset(e.to_string()))?;
    }
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint restore",
            "id": id,
            "restored_count": manifest.files.len(),
            "removed_files": removed,
        }));
    } else {
        println!(
            "restored checkpoint `{id}` ({} files restored, {} removed)",
            manifest.files.len(),
            removed.len()
        );
    }
    Ok(0)
}

pub(crate) fn run_diff(id: &str, path: &Path, json_output: bool) -> Result<u8, CliError> {
    let cp_dir = checkpoint_dir(path, id)?;
    let manifest = load_manifest(&cp_dir)?;
    let current = collect_tracked_files(path)?;
    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (rel, before) in &manifest.files {
        match current.get(rel) {
            Some(bytes) => {
                let after = sha256::hex(bytes);
                if &after != before {
                    changed.push(json!({
                        "path": rel,
                        "before_sha256": before,
                        "after_sha256": after,
                    }));
                }
            }
            None => removed.push(json!({ "path": rel, "sha256": before })),
        }
    }
    for (rel, bytes) in &current {
        if !manifest.files.contains_key(rel) {
            added.push(json!({ "path": rel, "sha256": sha256::hex(bytes) }));
        }
    }
    if json_output {
        crate::print_json(&json!({
            "ok": true,
            "command": "checkpoint diff",
            "id": id,
            "changed": changed,
            "added": added,
            "removed": removed,
        }));
    } else {
        println!(
            "checkpoint `{id}` diff: {} changed, {} added, {} removed",
            changed.len(),
            added.len(),
            removed.len()
        );
    }
    Ok(0)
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
