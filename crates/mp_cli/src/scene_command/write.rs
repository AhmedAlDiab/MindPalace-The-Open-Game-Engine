//! Exclusive same-directory staging, stale check and rename for scene saves.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CliError;

/// Exclusive sidecar write lock held across `--expect-rev` check and atomic rename.
pub(super) struct SceneWriteLock {
    lock_path: PathBuf,
}

impl SceneWriteLock {
    pub(super) fn acquire(destination: &Path) -> Result<Self, CliError> {
        let mut os = destination.as_os_str().to_os_string();
        os.push(".mp-write.lock");
        let lock_path = PathBuf::from(os);
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(f) => f,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(CliError::conflict(format!(
                    "scene write lock already held at {}",
                    lock_path.display()
                )));
            }
            Err(error) => {
                return Err(CliError::asset(format!(
                    "could not acquire scene write lock {}: {error}",
                    lock_path.display()
                )));
            }
        };
        let _ = writeln!(file, "pid={}", std::process::id());
        let _ = file.sync_all();
        Ok(Self { lock_path })
    }
}

impl Drop for SceneWriteLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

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
