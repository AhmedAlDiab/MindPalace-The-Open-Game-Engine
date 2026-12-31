//! Per-instance temporary/state directory isolation for parallel-safe headless runs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CliError;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// RAII temporary directory unique to one headless CLI invocation.
pub(crate) struct HeadlessRunDir(PathBuf);

impl HeadlessRunDir {
    /// Allocate a fresh per-invocation directory under the OS temp dir.
    pub(crate) fn create() -> Result<Self, CliError> {
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mp-run-{pid}-{nanos}-{seq}"));
        std::fs::create_dir_all(&dir).map_err(|e| {
            CliError::toolchain(format!(
                "could not create isolated headless dir {}: {e}",
                dir.display()
            ))
        })?;
        Ok(Self(dir))
    }

    /// Return the isolated directory path.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Isolate a child process's headless state and temp environment.
    pub(crate) fn apply_env(&self, cmd: &mut Command) {
        cmd.env("MP_HEADLESS_STATE_DIR", &self.0);
        if cfg!(windows) {
            cmd.env("TEMP", &self.0).env("TMP", &self.0);
        } else {
            cmd.env("TMPDIR", &self.0);
        }
        apply_linux_xdg_runtime_dir(&self.0, cmd);
    }
}

#[cfg(unix)]
fn apply_linux_xdg_runtime_dir(run_dir: &Path, cmd: &mut Command) {
    use std::os::unix::fs::PermissionsExt;
    let needs_fallback = std::env::var_os("XDG_RUNTIME_DIR").is_none_or(|dir| {
        if dir.is_empty() {
            return true;
        }
        let path = Path::new(&dir);
        !path.is_dir() || std::fs::metadata(path).map_or(true, |meta| meta.permissions().readonly())
    });
    if needs_fallback {
        let xdg = run_dir.join("xdg-runtime");
        if std::fs::create_dir_all(&xdg).is_ok() {
            let _ = std::fs::set_permissions(&xdg, std::fs::Permissions::from_mode(0o700));
            cmd.env("XDG_RUNTIME_DIR", xdg);
        }
    }
}

#[cfg(not(unix))]
fn apply_linux_xdg_runtime_dir(_run_dir: &Path, _cmd: &mut Command) {}

impl Drop for HeadlessRunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Write `bytes` to `dest` via a per-instance staging file + atomic rename so
/// concurrent readers/writers never observe a truncated artifact.
pub(crate) fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), CliError> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    let pid = std::process::id();
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.mp-tmp-{pid}-{seq}",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("output")
    );
    let staging = dest.with_file_name(tmp_name);
    if let Err(e) = std::fs::write(&staging, bytes) {
        let _ = std::fs::remove_file(&staging);
        return Err(CliError::asset(format!(
            "could not write staging file {}: {e}",
            staging.display()
        )));
    }
    std::fs::rename(&staging, dest).map_err(|e| {
        let _ = std::fs::remove_file(&staging);
        CliError::asset(format!("could not finalize {}: {e}", dest.display()))
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn xdg_fallback_respects_existing_valid_dir_and_creates_when_needed() {
        let run_dir = HeadlessRunDir::create().expect("run dir");
        let mut cmd = Command::new("true");
        apply_linux_xdg_runtime_dir(run_dir.path(), &mut cmd);
        let needs_fallback = std::env::var_os("XDG_RUNTIME_DIR").is_none_or(|dir| {
            dir.is_empty()
                || !Path::new(&dir).is_dir()
                || std::fs::metadata(&dir).map_or(true, |m| m.permissions().readonly())
        });
        let configured = cmd
            .get_envs()
            .find(|(k, _)| *k == "XDG_RUNTIME_DIR")
            .and_then(|(_, v)| v.map(PathBuf::from));
        if needs_fallback {
            assert_eq!(configured, Some(run_dir.path().join("xdg-runtime")));
        } else {
            assert_eq!(configured, None);
        }
    }
}
