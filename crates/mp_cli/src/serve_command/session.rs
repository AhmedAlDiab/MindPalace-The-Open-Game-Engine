//! Per-session isolated state directory and exclusive `session.lock` for `mp serve`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CliError;

static NEXT_SESSION: AtomicU64 = AtomicU64::new(0);

/// Holds an exclusive lockfile inside an isolated session directory.
pub(super) struct ServeSession {
    dir: PathBuf,
    lock_path: PathBuf,
    owned_dir: bool,
}

impl ServeSession {
    pub(super) fn acquire(explicit_dir: Option<&Path>) -> Result<Self, CliError> {
        let (dir, owned_dir) = if let Some(d) = explicit_dir {
            (d.to_path_buf(), false)
        } else {
            let pid = std::process::id();
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seq = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
            (
                std::env::temp_dir().join(format!("mp-serve-{pid}-{nanos}-{seq}")),
                true,
            )
        };
        fs::create_dir_all(&dir).map_err(|e| {
            CliError::toolchain(format!(
                "could not create serve session dir {}: {e}",
                dir.display()
            ))
        })?;
        let lock_path = dir.join("session.lock");
        let mut lock = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(file) => file,
            Err(e)
                if e.kind() == std::io::ErrorKind::AlreadyExists && is_stale_lock(&lock_path) =>
            {
                let _ = fs::remove_file(&lock_path);
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&lock_path)
                    .map_err(|err| {
                        CliError::conflict(format!(
                            "could not acquire session lock {}: {err}",
                            lock_path.display()
                        ))
                    })?
            }
            Err(e) => {
                return Err(CliError::conflict(format!(
                    "could not acquire session lock {}: {e}",
                    lock_path.display()
                )));
            }
        };
        writeln!(lock, "pid={}", std::process::id()).map_err(|e| {
            let _ = fs::remove_file(&lock_path);
            CliError::toolchain(format!("could not write session lock: {e}"))
        })?;
        let _ = lock.sync_all();
        Ok(Self {
            dir,
            lock_path,
            owned_dir,
        })
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }
}

fn is_stale_lock(lock_path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(lock_path) else {
        return false;
    };
    let Some(pid_str) = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("pid="))
    else {
        return false;
    };
    let Ok(pid) = pid_str.parse::<u32>() else {
        return false;
    };
    !pid_is_alive(pid)
}

#[cfg(unix)]
fn pid_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if Path::new("/proc").is_dir() {
        Path::new(&format!("/proc/{pid}")).exists()
    } else {
        true
    }
}

#[cfg(not(unix))]
fn pid_is_alive(_pid: u32) -> bool {
    true
}

impl Drop for ServeSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
        if self.owned_dir {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
