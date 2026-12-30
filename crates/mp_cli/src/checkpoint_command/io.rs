//! Atomic staging and SHA-256 verification helpers for `mp checkpoint`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::{Manifest, load_manifest, safe_rel_path, sha256};
use crate::CliError;

/// Write all tracked files and `manifest.json` into a sibling `.tmp` directory
/// and atomically swap it into `cp_dir` without disturbing an existing checkpoint on failure.
pub(super) fn stage_and_swap(
    parent_dir: &Path,
    cp_dir: &Path,
    id: &str,
    created_seq: u64,
    tracked: &BTreeMap<String, Vec<u8>>,
) -> Result<Manifest, CliError> {
    let tmp_dir = parent_dir.join(format!("{id}.tmp"));
    let old_dir = parent_dir.join(format!("{id}.old"));
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir).map_err(|e| CliError::asset(e.to_string()))?;
    }
    let files_dir = tmp_dir.join("files");
    fs::create_dir_all(&files_dir).map_err(|e| CliError::asset(e.to_string()))?;
    let mut hashes = BTreeMap::new();
    let stage_result = (|| -> Result<Manifest, CliError> {
        for (rel, bytes) in tracked {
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
            created_seq,
            files: hashes,
        };
        let encoded = serde_json::to_string_pretty(&manifest)
            .map_err(|e| CliError::toolchain(format!("JSON encode failed: {e}")))?;
        fs::write(tmp_dir.join("manifest.json"), format!("{encoded}\n"))
            .map_err(|e| CliError::asset(e.to_string()))?;
        Ok(manifest)
    })();
    let manifest = match stage_result {
        Ok(m) => m,
        Err(err) => {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(err);
        }
    };
    if cp_dir.exists() {
        if old_dir.exists() {
            let _ = fs::remove_dir_all(&old_dir);
        }
        if let Err(err) = fs::rename(cp_dir, &old_dir) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(CliError::asset(format!(
                "failed to stage previous checkpoint `{id}`: {err}"
            )));
        }
        if let Err(err) = fs::rename(&tmp_dir, cp_dir) {
            let _ = fs::rename(&old_dir, cp_dir);
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(CliError::asset(format!(
                "failed to swap new checkpoint `{id}` into place: {err}"
            )));
        }
        let _ = fs::remove_dir_all(&old_dir);
    } else if let Err(err) = fs::rename(&tmp_dir, cp_dir) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(CliError::asset(format!(
            "failed to finalize checkpoint `{id}`: {err}"
        )));
    }
    Ok(manifest)
}

/// Verified checkpoint payload: `(relative_path, file_bytes)` pairs.
pub(super) type VerifiedFiles = Vec<(PathBuf, Vec<u8>)>;

/// Load a checkpoint manifest and verify SHA-256 of every stored file before restoring.
pub(super) fn read_verified(
    cp_dir: &Path,
    id: &str,
) -> Result<(Manifest, VerifiedFiles), CliError> {
    let manifest = load_manifest(cp_dir)?;
    let files_dir = cp_dir.join("files");
    let mut verified: VerifiedFiles = Vec::with_capacity(manifest.files.len());
    for (rel, expected) in &manifest.files {
        let safe = safe_rel_path(rel)?;
        let src = files_dir.join(&safe);
        let bytes = fs::read(&src).map_err(|e| {
            CliError::asset(format!("checkpoint file {} missing: {e}", src.display()))
        })?;
        let actual = sha256::hex(&bytes);
        if actual != *expected {
            return Err(CliError::validation(format!(
                "checkpoint `{id}` file `{rel}` hash mismatch: expected {expected}, got {actual}"
            )));
        }
        verified.push((safe, bytes));
    }
    Ok((manifest, verified))
}
