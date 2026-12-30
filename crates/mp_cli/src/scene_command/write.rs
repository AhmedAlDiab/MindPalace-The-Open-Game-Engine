//! Exclusive same-directory staging, stale check and rename for scene saves.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CliError;

const STALE_LOCK_SECS: u64 = 300;

/// Exclusive sidecar write lock held across `--expect-rev` check and atomic rename.
pub(super) struct SceneWriteLock {
    lock_path: PathBuf,
}

impl SceneWriteLock {
    pub(super) fn acquire(destination: &Path) -> Result<Self, CliError> {
        let mut os = destination.as_os_str().to_os_string();
        os.push(".mp-write.lock");
        let lock_path = PathBuf::from(os);
        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    let ts = now_secs();
                    let _ = writeln!(file, "pid={}\nts={ts}", std::process::id());
                    let _ = file.sync_all();
                    return Ok(Self { lock_path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let info = read_lock_info(&lock_path);
                    let dead = info.pid.is_some_and(|pid| !is_pid_alive(pid));
                    let expired = info
                        .ts
                        .is_some_and(|ts| now_secs().saturating_sub(ts) > STALE_LOCK_SECS);
                    if attempt == 0 && (dead || expired) {
                        let _ = std::fs::remove_file(&lock_path);
                        continue;
                    }
                    let holder = info
                        .pid
                        .map(|pid| format!(" (pid={pid})"))
                        .unwrap_or_default();
                    return Err(CliError::conflict(format!(
                        "scene write lock already held at {}{holder}",
                        lock_path.display()
                    )));
                }
                Err(error) => {
                    return Err(CliError::asset(format!(
                        "could not acquire scene write lock {}: {error}",
                        lock_path.display()
                    )));
                }
            }
        }
        Err(CliError::conflict(format!(
            "scene write lock already held at {}",
            lock_path.display()
        )))
    }
}

impl Drop for SceneWriteLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

struct LockInfo {
    pid: Option<u32>,
    ts: Option<u64>,
}

fn read_lock_info(path: &Path) -> LockInfo {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut pid = None;
    let mut ts = None;
    for line in text.lines() {
        if let Some(val) = line.strip_prefix("pid=") {
            pid = val.trim().parse().ok();
        } else if let Some(val) = line.strip_prefix("ts=") {
            ts = val.trim().parse().ok();
        }
    }
    LockInfo { pid, ts }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::path::Path::new(&format!("/proc/{pid}")).exists()
        || std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    pid != 0
}

#[cfg(not(any(unix, windows)))]
fn is_pid_alive(_pid: u32) -> bool {
    false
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_dead_pid_lock_is_recovered() {
        let dir = std::env::temp_dir().join(format!("mp-lock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("test.scene.json");
        std::fs::write(&scene, "{}").unwrap();
        let lock_path = dir.join("test.scene.json.mp-write.lock");
        std::fs::write(&lock_path, format!("pid=99999999\nts={}\n", now_secs())).unwrap();

        let lock = SceneWriteLock::acquire(&scene).expect("dead pid lock should be recovered");
        drop(lock);
        assert!(!lock_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
