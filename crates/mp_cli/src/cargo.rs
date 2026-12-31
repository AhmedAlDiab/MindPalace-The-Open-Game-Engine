//! The cargo seam used to forward commands to a compiled game binary.
//!
//! A compiled project (`Cargo.toml` with `[[bin]]` + `mp_runner`) owns its own
//! `mp_runner` binary, so `mp sim`/`snap`/`preview` delegate to `cargo run`.
//! Two properties matter and both live here:
//!
//! * The child's exit code is mapped into the documented `0–5` range, because
//!   cargo reports its own build failures as `101` and a signal-terminated
//!   child has no code at all.
//! * Under `--json`, stdout must carry exactly one JSON object. Both streams
//!   are captured; only manifest fallback metadata requires re-encoding a
//!   valid report. Invalid stdout hands the envelope back to `main`.

use std::io::Write;
use std::path::Path;
use std::process::Command as CargoCommand;

use crate::{CliError, EXIT_TOOLCHAIN};

/// Fold a child exit status into the documented `0–5` range.
///
/// Anything outside it (`6`, cargo's `101`, a killed child's `None`) becomes
/// [`EXIT_TOOLCHAIN`], so a caller never has to understand cargo's conventions.
fn map_exit_code(code: Option<i32>) -> u8 {
    match code {
        Some(code) if (0..=5).contains(&code) => code as u8,
        _ => EXIT_TOOLCHAIN,
    }
}

/// Run a prebuilt host runner binary directly without invoking `cargo build`.
///
/// Fails with [`CliError::toolchain`] (exit 4) when the binary is not yet built.
#[cfg(test)]
pub fn run_no_build(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
) -> Result<u8, CliError> {
    run_no_build_with_profile(root, package, command, args, json, None)
}

/// Run a prebuilt host runner binary for an optional Cargo profile without invoking `cargo build`.
///
/// Fails with [`CliError::toolchain`] (exit 4) when the binary is not yet built.
pub fn run_no_build_with_profile(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
    profile: Option<&str>,
) -> Result<u8, CliError> {
    let bin = find_prebuilt_bin(root, package, profile).ok_or_else(|| {
        CliError::toolchain("host binary not built yet; run without --no-build first")
    })?;
    let mut cmd = CargoCommand::new(&bin);
    cmd.current_dir(root).arg(command).args(args);
    let _run_dir = crate::headless_env::HeadlessRunDir::create().ok();
    if let Some(dir) = _run_dir.as_ref() {
        dir.apply_env(&mut cmd);
    }
    let launch = |error: std::io::Error| {
        CliError::toolchain(format!("could not launch {}: {error}", bin.display()))
    };
    if !json {
        let status = cmd.status().map_err(launch)?;
        return Ok(map_exit_code(status.code()));
    }
    let output = cmd.output().map_err(launch)?;
    let code = map_exit_code(output.status.code());
    let Some(report) = valid_report(&output.stdout) else {
        forward(&[], &output.stderr);
        let code = if code == 0 { EXIT_TOOLCHAIN } else { code };
        return Err(CliError {
            code,
            message: format!(
                "{} exited {} (mapped to exit {code}) without writing a JSON report containing exactly one object{}",
                bin.display(),
                output
                    .status
                    .code()
                    .map_or_else(|| "without status".to_owned(), |raw| raw.to_string()),
                stderr_excerpt(&output.stderr, root),
            ),
            report: None,
            json_emitted: false,
        });
    };
    if crate::manifest::defaults_used() {
        crate::print_json_with(&report, args.iter().any(|arg| arg == "--verbose"));
        forward(&[], &output.stderr);
    } else {
        forward(&output.stdout, &output.stderr);
    }
    Ok(code)
}

fn find_prebuilt_bin(
    root: &Path,
    package: &str,
    requested_profile: Option<&str>,
) -> Option<std::path::PathBuf> {
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let exe_suffix = std::env::consts::EXE_SUFFIX;
    let profiles: Vec<&str> = match requested_profile {
        Some(p) => vec![p],
        None => vec!["debug", "release"],
    };
    let mut names = vec![package.to_owned()];
    if let Some(bin_name) = resolve_bin_name(root, package)
        && bin_name != package
    {
        names.insert(0, bin_name);
    }
    for profile in profiles {
        for name in &names {
            let candidate = target_dir.join(profile).join(format!("{name}{exe_suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn resolve_bin_name(root: &Path, package: &str) -> Option<String> {
    let root_manifest =
        crate::cargo_manifest::CargoManifest::read(&root.join("Cargo.toml")).ok()?;
    if root_manifest.runner_package() == Some(package) {
        return root_manifest.runner_bin_name().map(str::to_owned);
    }
    for member in root_manifest.workspace?.members {
        let member_path = root.join(member).join("Cargo.toml");
        if let Ok(member_manifest) = crate::cargo_manifest::CargoManifest::read(&member_path)
            && member_manifest.runner_package() == Some(package)
        {
            return member_manifest.runner_bin_name().map(str::to_owned);
        }
    }
    None
}

/// Build the `cargo run` argument list for forwarding a command to a compiled game binary.
pub(crate) fn build_cargo_run_args(
    package: &str,
    command: &str,
    args: &[String],
    profile: Option<&str>,
    no_default_features: bool,
) -> Vec<String> {
    let mut out = vec![
        "run".to_owned(),
        "--quiet".to_owned(),
        "--package".to_owned(),
        package.to_owned(),
    ];
    if no_default_features {
        out.push("--no-default-features".to_owned());
    }
    if let Some(profile) = profile {
        out.push("--profile".to_owned());
        out.push(profile.to_owned());
    }
    out.push("--".to_owned());
    out.push(command.to_owned());
    out.extend(args.iter().cloned());
    out
}

/// Run `cargo run --quiet --package <package> -- <command> <args>` in `root`.
///
/// Returns the mapped exit code. When the child failed without printing an
/// object the returned error asks `main` to emit the fallback envelope.
pub fn run(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
) -> Result<u8, CliError> {
    run_with_profile(root, package, command, args, json, None)
}

/// Run `cargo run --quiet --package <package> [--no-default-features] [--profile <name>] -- <command> <args>` in `root`.
pub fn run_with_profile(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
    profile: Option<&str>,
) -> Result<u8, CliError> {
    run_with_options(root, package, command, args, json, profile, false)
}

/// Run `cargo run` with explicit profile and `--no-default-features` forwarding.
pub fn run_with_options(
    root: &Path,
    package: &str,
    command: &str,
    args: &[String],
    json: bool,
    profile: Option<&str>,
    no_default_features: bool,
) -> Result<u8, CliError> {
    let program = "cargo";
    let mut cargo = CargoCommand::new(program);
    let cargo_args = build_cargo_run_args(package, command, args, profile, no_default_features);
    cargo.current_dir(root).args(&cargo_args);
    crate::toolchain_preflight::apply_cargo_cache_env(&mut cargo, root);
    let _run_dir = crate::headless_env::HeadlessRunDir::create().ok();
    if let Some(dir) = _run_dir.as_ref() {
        dir.apply_env(&mut cargo);
    }
    let launch =
        |error: std::io::Error| CliError::toolchain(format!("could not launch {program}: {error}"));

    if !json {
        let status = cargo.status().map_err(launch)?;
        return Ok(map_exit_code(status.code()));
    }

    let output = cargo.output().map_err(launch)?;
    let code = map_exit_code(output.status.code());
    let Some(report) = valid_report(&output.stdout) else {
        forward(&[], &output.stderr);
        let code = if code == 0 { EXIT_TOOLCHAIN } else { code };
        // A build failure or panic leaves stdout empty: the child owns no
        // envelope, so `main` prints one and the caller still gets valid JSON.
        return Err(CliError {
            code,
            message: format!(
                "{program} run failed ({}; mapped to exit {code}) without writing a JSON report containing exactly one object{}",
                crate::process_diag::failure_context(output.status),
                stderr_excerpt(&output.stderr, root),
            ),
            report: None,
            json_emitted: false,
        });
    };
    if crate::manifest::defaults_used() {
        crate::print_json_with(&report, args.iter().any(|arg| arg == "--verbose"));
        forward(&[], &output.stderr);
    } else {
        forward(&output.stdout, &output.stderr);
    }
    Ok(code)
}

fn valid_report(stdout: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice(stdout)
        .ok()
        .filter(serde_json::Value::is_object)
}

/// Keep the build error and its cause, not the full environment or command line.
fn stderr_excerpt(stderr: &[u8], root: &Path) -> String {
    let mut errors = Vec::new();
    let mut tail = std::collections::VecDeque::new();
    for raw in String::from_utf8_lossy(stderr).lines() {
        let clean = crate::build_log::sanitize_line(raw);
        let line = clean.trim();
        let lower = line.to_ascii_lowercase();
        if line.is_empty()
            || line.contains(" | ")
            || line.starts_with('|')
            || line.starts_with("cargo:")
            || line.starts_with("---")
            || line.starts_with("process didn't exit successfully:")
            || line.contains("`rustc ")
            || [
                "password",
                "secret",
                "token",
                "authorization",
                "api_key",
                "private_key",
                "credential",
                "://",
            ]
            .iter()
            .any(|key| lower.contains(key))
        {
            continue;
        }
        let line = if root.is_absolute() {
            line.replace(root.to_string_lossy().as_ref(), "<project>")
        } else {
            line.to_owned()
        };
        let text: String = line
            .split_whitespace()
            .map(|word| {
                if word.contains(['/', '\\']) {
                    "<path>"
                } else {
                    word
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(300)
            .collect();
        if errors.contains(&text) || tail.contains(&text) {
            continue;
        }
        // A build script's actual prerequisite is often plain text following
        // Cargo's generic error header. Reserve room for both ends of the log.
        if errors.len() < 3
            && [
                "error",
                "failed",
                "not found",
                "missing",
                "required",
                "install",
                "help:",
            ]
            .iter()
            .any(|pattern| lower.contains(pattern))
        {
            errors.push(text);
        } else {
            if tail.len() == 3 {
                tail.pop_front();
            }
            tail.push_back(text);
        }
    }
    errors.extend(tail);
    if errors.is_empty() {
        String::new()
    } else {
        format!("; stderr: {}", errors.join("; "))
    }
}
#[test]
fn delegated_stdout_requires_one_object() {
    for s in ["", "log {}", "{} {}", "[]", "null", "{bad"] {
        assert!(valid_report(s.as_bytes()).is_none());
    }
    assert!(valid_report(b" {}\n").is_some());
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
    fn child_stderr_is_actionable_bounded_and_sanitized() {
        let log = format!(
            "noise\n\x1b[31merror: build failed\x1b[0m\n  missing g++ at /private/bin/compiler\nTOKEN=hidden\n{}",
            "error: λ".repeat(500)
        );
        let excerpt = stderr_excerpt(log.as_bytes(), Path::new("."));
        assert!(excerpt.contains("error: build failed"));
        assert!(excerpt.contains("missing g++"));
        assert!(!excerpt.contains(['\x1b', '/']));
        assert!(!excerpt.contains("hidden"));
        assert!(excerpt.chars().count() < 400);
        assert!(stderr_excerpt(b"", Path::new(".")).is_empty());
        let log = b"error: failed to run custom build command\n--- stderr\nset CXX to g++";
        let excerpt = stderr_excerpt(log, Path::new("."));
        assert!(excerpt.contains("set CXX to g++"));
    }

    #[test]
    fn documented_codes_pass_through_untouched() {
        for code in 0..=5_i32 {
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
        for code in [Some(6), Some(101), Some(255), Some(-1), None] {
            assert_eq!(
                map_exit_code(code),
                EXIT_TOOLCHAIN,
                "{code:?} must not leak an undocumented exit status"
            );
        }
    }

    #[test]
    fn no_build_missing_binary_returns_exit_4_with_guidance() {
        let dir = std::env::temp_dir().join(format!("mp-no-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = run_no_build(&dir, "nonexistent-mp-runner-bin", "sim", &[], false)
            .expect_err("missing prebuilt binary must fail");
        assert_eq!(err.code, EXIT_TOOLCHAIN);
        assert!(err.message.contains("host binary not built yet"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cargo_run_args_forward_no_default_features() {
        let args = build_cargo_run_args(
            "demo-host",
            "sim",
            &["--ticks".into(), "10".into()],
            None,
            true,
        );
        assert!(args.contains(&"--no-default-features".to_owned()));
        let dd = args.iter().position(|a| a == "--").unwrap();
        let ndf = args
            .iter()
            .position(|a| a == "--no-default-features")
            .unwrap();
        assert!(ndf < dd, "--no-default-features must precede `--`");
    }

    #[test]
    fn find_prebuilt_bin_checks_bin_name_in_host_manifest() {
        let root = std::env::temp_dir().join(format!("mp-find-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("host")).unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\n[workspace]\nmembers = [\"host\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("host/Cargo.toml"),
            "[package]\nname = \"demo-host\"\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n[dependencies]\nmp_runner = { package = \"mindpalace-runner\", path = \"../runner\" }\n",
        )
        .unwrap();
        let expected = root
            .join("target/debug")
            .join(format!("demo{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&expected, b"").unwrap();
        assert_eq!(find_prebuilt_bin(&root, "demo-host", None), Some(expected));
        let _ = std::fs::remove_dir_all(&root);
    }
}
