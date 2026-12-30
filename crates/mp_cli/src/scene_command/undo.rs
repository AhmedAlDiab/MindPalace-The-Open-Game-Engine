//! Content-derived LF-normalized scene revisions and single-step atomic undo sidecars.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::CliError;
use crate::scene_command::write::write_atomically;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct UndoRecord {
    pub(super) scene: String,
    pub(super) prev_rev: String,
    pub(super) written_rev: String,
    pub(super) content: String,
}

/// Deterministic 16-hex FNV-1a 64-bit revision token over LF-normalized bytes.
pub(crate) fn scene_rev(bytes: &[u8]) -> String {
    let normalized = crate::agent_pack::normalize_line_endings(bytes);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn hash8(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn relative_key(root: &Path, abs_scene: &Path) -> String {
    abs_scene
        .strip_prefix(root)
        .unwrap_or(abs_scene)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Resolve the single-step undo sidecar strictly under `<project_root>/.mindpalace/undo/`.
pub(super) fn undo_path_for(scene_path: &Path) -> Result<(PathBuf, String), CliError> {
    let abs_scene = mp_platform::assets::absolute(scene_path);
    let root = mp_platform::assets::project_root(&abs_scene);
    let rel = relative_key(&root, &abs_scene);
    let stem: String = abs_scene
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("scene")
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let filename = format!("{stem}-{:08x}.undo.json", hash8(&rel));
    let undo_dir = root.join(".mindpalace").join("undo");
    let candidate = undo_dir.join(&filename);
    if !candidate.starts_with(&undo_dir) {
        return Err(CliError::validation(
            "undo snapshot path escaped project root",
        ));
    }
    Ok((candidate, rel))
}

pub(super) fn save_undo_snapshot(
    scene_path: &Path,
    prev_bytes: &[u8],
    written_bytes: &[u8],
) -> Result<PathBuf, CliError> {
    let (undo_path, rel) = undo_path_for(scene_path)?;
    let dir = undo_path
        .parent()
        .ok_or_else(|| CliError::asset("undo snapshot directory missing"))?;
    std::fs::create_dir_all(dir)
        .map_err(|error| CliError::asset(format!("could not create {}: {error}", dir.display())))?;
    let content = String::from_utf8(prev_bytes.to_vec())
        .map_err(|error| CliError::validation(format!("scene is not UTF-8: {error}")))?;
    let record = UndoRecord {
        scene: rel,
        prev_rev: scene_rev(prev_bytes),
        written_rev: scene_rev(written_bytes),
        content,
    };
    let encoded = serde_json::to_vec(&record)
        .map_err(|error| CliError::asset(format!("could not encode undo snapshot: {error}")))?;

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = dir.join(format!(
        ".mp-undo-{}-{}-{nonce}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|error| CliError::asset(format!("could not create undo temp file: {error}")))?;
    if let Err(error) = file
        .write_all(&encoded)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(CliError::asset(format!(
            "could not write undo snapshot: {error}"
        )));
    }
    drop(file);
    std::fs::rename(&tmp, &undo_path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        CliError::asset(format!("could not commit undo snapshot: {error}"))
    })?;
    sync_parent_dir(dir);
    Ok(undo_path)
}

#[cfg(unix)]
fn sync_parent_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_dir(_dir: &Path) {}

enum UndoLoad {
    Missing,
    Loaded(UndoRecord),
    Corrupt(String),
}

pub(super) fn load_undo_snapshot(scene_path: &Path) -> Option<UndoRecord> {
    let (undo_path, _) = undo_path_for(scene_path).ok()?;
    match load_undo_record(&undo_path) {
        UndoLoad::Loaded(record) => Some(record),
        UndoLoad::Missing | UndoLoad::Corrupt(_) => None,
    }
}

fn load_undo_record(undo_path: &Path) -> UndoLoad {
    match std::fs::read(undo_path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(record) => UndoLoad::Loaded(record),
            Err(err) => UndoLoad::Corrupt(err.to_string()),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => UndoLoad::Missing,
        Err(err) => UndoLoad::Corrupt(err.to_string()),
    }
}

pub(crate) fn run_undo(
    path: &Path,
    dry_run: bool,
    force: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let (undo_path, rel) = undo_path_for(&scene_path)?;
    let record = match load_undo_record(&undo_path) {
        UndoLoad::Loaded(record) => record,
        UndoLoad::Missing => {
            let msg = format!("no undo snapshot found for {}", scene_path.display());
            if json_output {
                crate::print_json_with(
                    &json!({
                        "ok": false,
                        "exit_code": crate::EXIT_ASSET,
                        "error_code": "NO_UNDO_SNAPSHOT",
                        "error": msg,
                        "file": scene_path.display().to_string(),
                    }),
                    verbose,
                );
            }
            return Err(CliError::asset(msg).reported_if(json_output));
        }
        UndoLoad::Corrupt(detail) => {
            let msg = format!(
                "corrupt undo snapshot for {}: {detail}",
                scene_path.display()
            );
            if json_output {
                crate::print_json_with(
                    &json!({
                        "ok": false,
                        "exit_code": crate::EXIT_VALIDATION,
                        "error_code": "CORRUPT_UNDO_SNAPSHOT",
                        "error": msg,
                        "file": scene_path.display().to_string(),
                    }),
                    verbose,
                );
            }
            return Err(CliError::validation(msg).reported_if(json_output));
        }
    };
    if record.scene != rel {
        let msg = format!(
            "undo snapshot belongs to '{}' instead of '{}'",
            record.scene, rel
        );
        if json_output {
            crate::print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": crate::EXIT_CONFLICT,
                    "error_code": "REV_MISMATCH",
                    "error": msg,
                    "file": scene_path.display().to_string(),
                }),
                verbose,
            );
        }
        return Err(CliError::conflict(msg).reported_if(json_output));
    }
    let current = std::fs::read(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let current_rev = scene_rev(&current);
    if !force && current_rev != record.written_rev {
        let msg = format!(
            "scene modified since last edit (expected rev {}, found {})",
            record.written_rev, current_rev
        );
        if json_output {
            crate::print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": crate::EXIT_CONFLICT,
                    "error_code": "REV_MISMATCH",
                    "error": msg,
                    "file": scene_path.display().to_string(),
                    "expected_rev": record.written_rev,
                    "actual_rev": current_rev,
                }),
                verbose,
            );
        }
        return Err(CliError::conflict(msg).reported_if(json_output));
    }
    let restored_rev = scene_rev(record.content.as_bytes());
    let changed = current != record.content.as_bytes();
    if changed && !dry_run {
        write_atomically(&scene_path, &current, record.content.as_bytes())?;
    }
    if !dry_run {
        std::fs::remove_file(&undo_path).map_err(|error| {
            CliError::asset(format!(
                "could not remove undo snapshot {}: {error}",
                undo_path.display()
            ))
        })?;
    }
    let status = if !changed {
        "unchanged"
    } else if dry_run {
        "dry-run"
    } else {
        "restored"
    };
    let payload: Value = json!({
        "ok": true,
        "command": "scene undo",
        "file": scene_path.display().to_string(),
        "dry_run": dry_run,
        "changed": changed && !dry_run,
        "would_change": changed,
        "prev_rev": current_rev,
        "rev": restored_rev,
        "status": status,
    });
    if json_output {
        crate::print_json_with(&payload, verbose);
    } else {
        println!("scene {status} {}", scene_path.display());
    }
    Ok(0)
}
