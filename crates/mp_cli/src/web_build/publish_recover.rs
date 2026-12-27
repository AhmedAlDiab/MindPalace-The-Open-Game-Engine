//! Crash recovery for the output directory swap in `commit_stage`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Restore the newest `.mp-web-backup-*` sibling when `target` is missing.
///
/// A crash between moving the old output aside and renaming the stage into
/// place leaves only the backup; this runs before any new stage is created.
/// Returns `true` when a backup was restored.
pub(crate) fn recover_backup(target: &Path) -> bool {
    if !fs::symlink_metadata(target).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return false;
    }
    let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return false;
    };
    let mut newest: Option<(SystemTime, String, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(".mp-web-backup-") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        let replace = match &newest {
            None => true,
            Some((prev_t, prev_n, _)) => (mtime, &name) > (*prev_t, prev_n),
        };
        if replace {
            newest = Some((mtime, name, entry.path()));
        }
    }
    match newest {
        Some((_, _, backup)) => fs::rename(backup, target).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mp-recover-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn restores_newest_backup_when_target_is_missing() {
        let dir = temp("missing");
        fs::create_dir(dir.join(".mp-web-backup-1-0")).unwrap();
        fs::write(dir.join(".mp-web-backup-1-0/old.txt"), "old").unwrap();
        let target = dir.join("out");
        assert!(recover_backup(&target));
        assert!(target.join("old.txt").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaves_existing_target_and_backups_alone() {
        let dir = temp("present");
        fs::create_dir(dir.join("out")).unwrap();
        fs::create_dir(dir.join(".mp-web-backup-1-0")).unwrap();
        assert!(!recover_backup(&dir.join("out")));
        assert!(dir.join(".mp-web-backup-1-0").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }
}
