//! Isolated GPU diagnostics with a bounded child lifetime and retained-file output.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const WORKER_MARKER: &str = "MP_PRIVATE_DOCTOR_GPU_WORKER";
const MAX_OUTPUT: u64 = 64 * 1024;
const POLL: Duration = Duration::from_millis(10);
static OUTPUT_IDS: AtomicU64 = AtomicU64::new(0);

/// Handle only the private no-argument worker, before CLI parsing or other probes.
pub(crate) fn worker_entry() -> Option<ExitCode> {
    if std::env::var_os(WORKER_MARKER).as_deref() != Some(std::ffi::OsStr::new("1"))
        || std::env::args_os().count() != 1
    {
        return None;
    }
    // This branch never launches commands, so its marker cannot escape to tools.
    let value = match mp_render_2d::HeadlessRenderer::new(8, 8) {
        Ok(renderer) => {
            let info = renderer.adapter_info();
            json!({
                "name": info.name,
                "backend": info.backend,
                "device_type": info.device_type,
                "driver": info.driver,
                "driver_info": info.driver_info,
                "vendor": info.vendor,
                "device": info.device,
            })
        }
        Err(error) => json!({ "error": error.to_string() }),
    };
    let mut stdout = std::io::stdout().lock();
    let written = serde_json::to_writer(&mut stdout, &value).is_ok()
        && stdout.write_all(b"\n").is_ok()
        && stdout.flush().is_ok();
    Some(if written {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(4)
    })
}

/// Probe in a fresh process; a stuck driver cannot block the parent indefinitely.
pub(crate) fn probe() -> Value {
    let result = (|| {
        if std::env::var_os(WORKER_MARKER).is_some() {
            return Err("GPU worker marker is reserved for the no-argument child".to_owned());
        }
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut command = Command::new(executable);
        command.env(WORKER_MARKER, "1");
        run_worker(command, Duration::from_secs(10))
    })();
    result.unwrap_or_else(|error| json!({ "error": error }))
}

/// A private regular file, never reopened by pathname after creation.
struct OutputFile {
    file: Option<File>,
    path: PathBuf,
}

impl OutputFile {
    fn create() -> Result<Self, String> {
        for _ in 0..64 {
            let id = OUTPUT_IDS.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("mp-doctor-gpu-{}-{id}.json", std::process::id()));
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            private_options(&mut options);
            match options.open(&path) {
                Ok(file) => {
                    return Ok(Self {
                        file: Some(file),
                        path,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("could not create GPU worker output: {error}")),
            }
        }
        Err("could not reserve private GPU worker output".to_owned())
    }
}

impl Drop for OutputFile {
    fn drop(&mut self) {
        // Windows must close the retained handle before removing the filename.
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
fn private_options(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600);
}

#[cfg(windows)]
fn private_options(options: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    // Deny pathname opens while the retained/inherited handles are live. Delete
    // on final close also covers a child whose termination cannot be confirmed.
    options.share_mode(0).custom_flags(0x0400_0000);
}

#[cfg(not(any(unix, windows)))]
fn private_options(_options: &mut OpenOptions) {}

/// Terminate on every early return without an unbounded wait or joining threads.
struct WorkerChild {
    child: Child,
    reaped: bool,
}

impl Drop for WorkerChild {
    fn drop(&mut self) {
        if self.reaped {
            return;
        }
        let _ = self.child.kill();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(250) {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => std::thread::sleep(POLL),
            }
        }
    }
}

/// Run the command with file-backed stdout and bound both polling and output reads.
fn run_worker(mut command: Command, timeout: Duration) -> Result<Value, String> {
    let start = Instant::now();
    let mut output = OutputFile::create()?;
    let file = output.file.as_mut().expect("retained output handle");
    let stdout = file.try_clone().map_err(|error| error.to_string())?;
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(stdout);
    let spawned = command.spawn();
    // Close Command's cloned stdout handle even on spawn failure (Windows).
    drop(command);
    let mut worker = WorkerChild {
        child: spawned.map_err(|error| format!("could not launch GPU worker: {error}"))?,
        reaped: false,
    };
    let status = loop {
        match worker.child.try_wait() {
            Ok(Some(status)) => {
                worker.reaped = true;
                break status;
            }
            Ok(None) => {}
            Err(error) => return Err(format!("could not poll GPU worker: {error}")),
        }
        let Some(remaining) = timeout.checked_sub(start.elapsed()) else {
            return Err("GPU probe timed out".to_owned());
        };
        std::thread::sleep(POLL.min(remaining));
    };
    if !status.success() {
        return Err(format!("GPU worker failed ({status})"));
    }
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_OUTPUT {
        return Err("GPU worker output is not a bounded regular file".to_owned());
    }
    file.rewind().map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_OUTPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err("GPU worker output exceeds size limit".to_owned());
    }
    parse_output(&bytes)
}

/// Accept exactly one worker object, never harness output or partial JSON.
fn parse_output(bytes: &[u8]) -> Result<Value, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid GPU worker JSON: {error}"))?;
    let valid = value.as_object().is_some_and(|object| {
        (object.len() == 1 && object.get("error").is_some_and(Value::is_string))
            || (object.len() == 7
                && ["name", "backend", "device_type", "driver", "driver_info"]
                    .iter()
                    .all(|key| object.get(*key).is_some_and(Value::is_string))
                && ["vendor", "device"]
                    .iter()
                    .all(|key| object.get(*key).and_then(Value::as_u64).is_some()))
    });
    if !valid {
        return Err("invalid GPU worker response fields".to_owned());
    }
    Ok(value)
}

#[cfg(test)]
#[path = "doctor_gpu_tests.rs"]
mod tests;
