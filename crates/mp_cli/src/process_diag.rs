//! Subprocess failure diagnostics: Unix signal decoding (including `SIGKILL`/OOM)
//! and resolved `rustc --version` reporting.

use std::process::ExitStatus;

/// Hint appended when a child process is terminated with `SIGKILL` (signal 9).
pub(crate) const SIGKILL_OOM_HINT: &str =
    "SIGKILL — likely OOM; retry with --release or CARGO_BUILD_JOBS=1";

/// Format a non-zero child [`ExitStatus`] including exit code or Unix signal.
pub(crate) fn format_exit_status(status: ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(code) = status.code() {
            return format!("exit code {code}");
        }
        if let Some(sig) = status.signal() {
            if sig == 9 {
                return format!("signal 9 ({SIGKILL_OOM_HINT})");
            }
            return format!("signal {sig}");
        }
        "terminated without exit code".to_owned()
    }
    #[cfg(not(unix))]
    {
        match status.code() {
            Some(code) => format!("exit code {code}"),
            None => "terminated without exit code".to_owned(),
        }
    }
}

/// Format raw exit code / Unix signal values (testable on all platforms).
#[cfg(test)]
pub(crate) fn format_status_parts(code: Option<i32>, signal: Option<i32>) -> String {
    if let Some(code) = code {
        return format!("exit code {code}");
    }
    if let Some(sig) = signal {
        if sig == 9 {
            return format!("signal 9 ({SIGKILL_OOM_HINT})");
        }
        return format!("signal {sig}");
    }
    "terminated without exit code".to_owned()
}

/// Return the resolved `rustc --version` line, or `"unknown"` if unavailable.
pub(crate) fn rustc_version_string() -> String {
    crate::toolchain_preflight::tool_first_line("rustc", &["--version"])
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Format a subprocess failure suffix with exit status/signal and `rustc --version`.
pub(crate) fn failure_context(status: ExitStatus) -> String {
    format!(
        "{}; rustc: {}",
        format_exit_status(status),
        rustc_version_string()
    )
}

#[cfg(test)]
#[path = "process_diag_tests.rs"]
mod tests;
