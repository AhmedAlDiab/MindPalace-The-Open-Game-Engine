//! The cargo seam used to forward commands to a compiled game binary.
//!
//! A compiled project (`Cargo.toml` with `[[bin]]` + `mp_runner`) owns its own
//! `mp_runner` binary, so `mp sim`/`snap`/`preview` delegate to `cargo run`.
//! Two properties matter and both live here:
//!
//! * The child's exit code is mapped into the documented `0–4` range, because
//!   cargo reports its own build failures as `101` and a signal-terminated
//!   child has no code at all.
//! * Under `--json`, stdout must carry exactly one JSON object. Both streams
//!   are captured and forwarded byte-for-byte, and a child with invalid stdout
//!   hands the envelope back to `main` instead of leaving stdout empty.

use std::io::Write;
use std::path::Path;
use std::process::Command as CargoCommand;

use crate::{CliError, EXIT_TOOLCHAIN};

/// Fold a child exit status into the documented `0–4` range.
///
/// Anything outside it (`5`, cargo's `101`, a killed child's `None`) becomes
/// [`EXIT_TOOLCHAIN`], so a caller never has to understand cargo's conventions.
fn map_exit_code(code: Option<i32>) -> u8 {
    match code {
        Some(code) if (0..=EXIT_TOOLCHAIN as i32).contains(&code) => code as u8,
        _ => EXIT_TOOLCHAIN,
    }
}

/// Run `cargo run --quiet --package <package> -- <command> <args>` in `root`.
///
/// Returns the mapped exit code. Under `--json` the child's streams are
/// forwarded verbatim; when the child failed without printing an object the
/// returned error asks `main` to emit the fallback envelope.
pub fn run(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
) -> Result<u8, CliError> {
    let program = "cargo";
    let mut cargo = CargoCommand::new(program);
    cargo
        .current_dir(root)
        .arg("run")
        .arg("--quiet")
        .arg("--package")
        .arg(package)
        .arg("--")
        .arg(command)
        .args(args);
    let launch =
        |error: std::io::Error| CliError::toolchain(format!("could not launch {program}: {error}"));

    if !json {
        let status = cargo.status().map_err(launch)?;
        return Ok(map_exit_code(status.code()));
    }

    let output = cargo.output().map_err(launch)?;
    let code = map_exit_code(output.status.code());
    if !valid_report(&output.stdout) {
        forward(&[], &output.stderr);
        let code = if code == 0 { EXIT_TOOLCHAIN } else { code };
        // A build failure or panic leaves stdout empty: the child owns no
        // envelope, so `main` prints one and the caller still gets valid JSON.
        return Err(CliError {
            code,
            message: format!(
                "{program} run exited {} (mapped to exit {code}) without writing a JSON report containing exactly one object",
                output
                    .status
                    .code()
                    .map_or_else(|| "without status".to_owned(), |raw| raw.to_string())
            ),
            report: None,
            json_emitted: false,
        });
    }
    forward(&output.stdout, &output.stderr);
    Ok(code)
}
fn valid_report(stdout: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(stdout).is_ok_and(|v| v.is_object())
}
#[test]
fn delegated_stdout_requires_one_object() {
    for s in ["", "log {}", "{} {}", "[]", "null", "{bad"] {
        assert!(!valid_report(s.as_bytes()));
    }
    assert!(valid_report(b" {}\n"));
}

/// Copy the child's captured streams to ours, byte for byte.
fn forward(stdout: &[u8], stderr: &[u8]) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(stdout);
    let _ = out.flush();
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(stderr);
    let _ = err.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_codes_pass_through_untouched() {
        for code in 0..=EXIT_TOOLCHAIN as i32 {
            assert_eq!(
                map_exit_code(Some(code)),
                code as u8,
                "exit {code} is part of the CLI contract"
            );
        }
    }

    #[test]
    fn cargo_failures_and_signals_become_exit_4() {
        // 101 is cargo's own build failure; `None` is a killed child.
        for code in [Some(5), Some(101), Some(255), Some(-1), None] {
            assert_eq!(
                map_exit_code(code),
                EXIT_TOOLCHAIN,
                "{code:?} must not leak an undocumented exit status"
            );
        }
    }
}
