//! Exclusive same-directory staging, stale check and rename for scene saves.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CliError;

pub(super) fn write_atomically(
    destination: &Path,
    original: &[u8],
    candidate: &[u8],
) -> Result<(), CliError> {
    let dir = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let staging = loop {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let path = dir.join(format!(
            ".mp-scene-{}-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            nonce
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(CliError::asset(format!(
                    "could not create staging file in {}: {error}",
                    dir.display()
                )));
            }
        }
    };
    let (staging_path, mut file) = staging;
    let cleanup = |path: &Path| {
        let _ = std::fs::remove_file(path);
    };
    if let Err(error) = file
        .write_all(candidate)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        cleanup(&staging_path);
        return Err(CliError::asset(format!(
            "could not write staging file: {error}"
        )));
    }
    drop(file);
    let current = std::fs::read(destination).map_err(|error| {
        cleanup(&staging_path);
        CliError::asset(format!(
            "could not re-read {}: {error}",
            destination.display()
        ))
    })?;
    if current != original {
        cleanup(&staging_path);
        return Err(CliError::asset(format!(
            "{} changed on disk since it was read; not overwritten",
            destination.display()
        )));
    }
    std::fs::rename(&staging_path, destination).map_err(|error| {
        cleanup(&staging_path);
        CliError::asset(format!(
            "could not replace {}: {error}",
            destination.display()
        ))
    })
}
