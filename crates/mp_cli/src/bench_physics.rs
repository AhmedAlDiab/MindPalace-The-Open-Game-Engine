//! Opt-in CPU benchmark. Only the trusted engine checkout supplies executable code.

use std::path::Path;
use std::process::Command;

use serde_json::json;

use crate::{CliError, engine_path, print_json_with};

const EXAMPLE: &str = "crates/mp_physics_2d/examples/physics_step.rs";
const BODY_COUNTS: [usize; 4] = [50, 100, 200, 256];

#[derive(Debug, serde::Serialize)]
struct StepRow {
    bodies: usize,
    frames: u64,
    avg_step_ms: f64,
}

pub(crate) fn run(
    engine_flag: Option<&Path>,
    frames: u64,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    if frames == 0 {
        return Err(CliError::validation("--frames must be positive"));
    }
    let root = engine_path::resolve_engine_root(engine_flag)
        .map_err(|error| CliError::toolchain(format!("bench --physics: {error}")))?;
    if !root.path.join(EXAMPLE).is_file() {
        return Err(CliError::toolchain(format!(
            "bench --physics: missing {EXAMPLE}; pass --engine-path <dir> for a matching engine checkout"
        )));
    }

    let mut cargo = Command::new("cargo");
    cargo.current_dir(&root.path).args([
        "run",
        "--quiet",
        "--locked",
        "-j",
        "1",
        "-p",
        "mindpalace-physics-2d",
        "--example",
        "physics_step",
    ]);
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        cargo.arg("--release");
        "release"
    };
    cargo.arg("--").arg(frames.to_string());
    let output = cargo.output().map_err(|error| {
        CliError::toolchain(format!(
            "bench --physics: could not launch cargo; check the checkout and Cargo on PATH: {error}"
        ))
    })?;
    let code = output.status.code();
    let rows = parse_output(code, &output.stdout, &output.stderr, frames)?;
    if json_output {
        print_json_with(
            &json!({
                "ok": true,
                "profile": profile,
                "frames": frames,
                "timing_gate_applies": false,
                "physics_step": rows,
            }),
            verbose,
        );
    } else {
        println!("physics_step (CPU, {profile}, {frames} frames, informational only)");
        for row in rows {
            println!("{} bodies: {:.6} ms/step", row.bodies, row.avg_step_ms);
        }
    }
    Ok(0)
}

// Do not forward child stdout: the CLI owns the sole JSON envelope even on failure.
fn parse_output(
    code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
    frames: u64,
) -> Result<Vec<StepRow>, CliError> {
    if code != Some(0) {
        let status = code.map_or_else(|| "no exit code".to_owned(), |n| format!("exit {n}"));
        let detail: String = String::from_utf8_lossy(stderr)
            .trim()
            .chars()
            .take(1024)
            .collect();
        return Err(CliError::toolchain(format!(
            "bench --physics: cargo run failed ({status}); check the Rust toolchain and locked engine checkout. {detail}"
        )));
    }
    let invalid = || {
        CliError::toolchain(
            "bench --physics: malformed physics_step output; use --engine-path with a matching \
             checkout (expected bodies, frames, avg_step_ms for 50/100/200/256 bodies)",
        )
    };
    let mut lines = std::str::from_utf8(stdout).map_err(|_| invalid())?.lines();
    let mut rows = Vec::with_capacity(BODY_COUNTS.len());
    for bodies in BODY_COUNTS {
        let mut fields = lines.next().ok_or_else(invalid)?.split_ascii_whitespace();
        let count = fields.next().and_then(|s| s.parse::<usize>().ok());
        let measured = fields.next().and_then(|s| s.parse::<u64>().ok());
        let avg_step_ms = fields
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|ms| ms.is_finite() && *ms >= 0.0)
            .ok_or_else(invalid)?;
        if count != Some(bodies) || measured != Some(frames) || fields.next().is_some() {
            return Err(invalid());
        }
        rows.push(StepRow {
            bodies,
            frames,
            avg_step_ms,
        });
    }
    if lines.next().is_some() {
        return Err(invalid());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "50 10 0\n100 10 0.125\n200 10 1e-3\n256 10 25\n";

    #[test]
    fn physics_rows_are_ordered_and_informational() {
        let rows = parse_output(Some(0), VALID.as_bytes(), b"warning", 10).unwrap();
        assert_eq!(
            json!(rows),
            json!([
                {"bodies": 50, "frames": 10, "avg_step_ms": 0.0},
                {"bodies": 100, "frames": 10, "avg_step_ms": 0.125},
                {"bodies": 200, "frames": 10, "avg_step_ms": 0.001},
                {"bodies": 256, "frames": 10, "avg_step_ms": 25.0},
            ])
        );
    }

    #[test]
    fn malformed_physics_rows_are_toolchain_errors() {
        for bad in [
            VALID.replace("100 10 0.125\n", ""),
            VALID.replace("100 10", "50 10"),
            VALID.replace("100 10 0.125\n200 10 1e-3", "200 10 1e-3\n100 10 0.125"),
            VALID.replace("256 10", "256 9"),
            VALID.replace("0.125", "NaN"),
            VALID.replace("0.125", "inf"),
            VALID.replace("0.125", "-1"),
            VALID.replace("0.125", "0.125 extra"),
            format!("{VALID}256 10 1\n"),
        ] {
            let error = parse_output(Some(0), bad.as_bytes(), b"", 10).unwrap_err();
            assert_eq!(error.code, crate::EXIT_TOOLCHAIN, "{bad}");
            assert!(error.message.contains("physics_step"));
        }
    }

    #[test]
    fn failed_child_rejects_even_complete_records() {
        for code in [Some(1), Some(101), None] {
            let error = parse_output(code, VALID.as_bytes(), b"build failed", 10).unwrap_err();
            assert_eq!(error.code, crate::EXIT_TOOLCHAIN);
            assert!(error.message.contains("build failed"));
        }
    }
}
