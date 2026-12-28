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

#[cfg(windows)]
fn pid_is_alive(pid: u32) -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: u32 = 5;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(
            desired_access: u32,
            inherit_handle: i32,
            process_id: u32,
        ) -> *mut core::ffi::c_void;
        fn GetExitCodeProcess(process: *mut core::ffi::c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(object: *mut core::ffi::c_void) -> i32;
        fn GetLastError() -> u32;
    }

    if pid == 0 {
        return false;
    }
    // SAFETY: Standard Win32 handle lifecycle; non-null handles returned by
    // OpenProcess are closed unconditionally before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code);
        CloseHandle(handle);
        ok != 0 && exit_code == STILL_ACTIVE
    }
}

#[cfg(not(any(unix, windows)))]
fn pid_is_alive(pid: u32) -> bool {
    pid != 0
}

impl Drop for ServeSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
        if self.owned_dir {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_zero_is_dead_and_current_pid_is_alive() {
        assert!(!pid_is_alive(0));
        assert!(pid_is_alive(std::process::id()));
    }

    #[test]
    fn is_stale_lock_distinguishes_dead_and_live_pids() {
        let dir =
            std::env::temp_dir().join(format!("mp-serve-session-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let lock_path = dir.join("session.lock");

        fs::write(&lock_path, "pid=0\n").unwrap();
        assert!(is_stale_lock(&lock_path));

        fs::write(&lock_path, format!("pid={}\n", std::process::id())).unwrap();
        assert!(!is_stale_lock(&lock_path));

        let _ = fs::remove_file(&lock_path);
        let _ = fs::remove_dir_all(&dir);
    }
}
