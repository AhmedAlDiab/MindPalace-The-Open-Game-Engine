//! `mp doctor --timing`: cold vs warm `mp new --template rust && mp check` benchmark.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::{CliError, EXIT_TOOLCHAIN, engine_path, print_json_with, toolchain_preflight};

struct TempDir(PathBuf);

impl TempDir {
    fn create(prefix: &str) -> Result<Self, CliError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{nonce}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", dir.display())))?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct RunSample {
    new_ms: u64,
    check_ms: u64,
    total_ms: u64,
    ok: bool,
}

pub(crate) fn run(
    engine_flag: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let engine = engine_path::resolve_engine_root(engine_flag).map_err(CliError::toolchain)?;
    let engine_root = std::path::absolute(&engine.path)
        .map_err(|e| CliError::asset(format!("could not resolve engine root: {e}")))?;
    let exe = std::env::current_exe()
        .map_err(|e| CliError::toolchain(format!("could not locate mp executable: {e}")))?;

    let temp = TempDir::create("mp-doctor-timing")?;
    let shared_target = temp.0.join("shared_target");
    let cold_dir = temp.0.join("cold_proj");
    let warm_dir = temp.0.join("warm_proj");

    let cold = measure_run(&exe, &engine_root, &cold_dir, &shared_target, true)?;
    let warm = measure_run(&exe, &engine_root, &warm_dir, &shared_target, false)?;

    let ok = cold.ok && warm.ok;
    let speedup_x = if warm.check_ms > 0 {
        ((cold.check_ms as f64 / warm.check_ms as f64) * 100.0).round() / 100.0
    } else {
        0.0
    };
    let sccache = toolchain_preflight::sccache_available();
    let shared_dir = toolchain_preflight::shared_target_dir().map(|p| p.display().to_string());

    if json_output {
        let mut report = json!({
            "ok": ok,
            "command": "doctor --timing",
            "template": "rust",
            "cold": {
                "ok": cold.ok,
                "new_ms": cold.new_ms,
                "check_ms": cold.check_ms,
                "total_ms": cold.total_ms,
            },
            "warm": {
                "ok": warm.ok,
                "new_ms": warm.new_ms,
                "check_ms": warm.check_ms,
                "total_ms": warm.total_ms,
            },
            "speedup_x": speedup_x,
            "sccache": sccache,
            "shared_target_dir": shared_dir,
        });
        if !ok {
            report["exit_code"] = json!(EXIT_TOOLCHAIN);
            report["error"] = json!("timing benchmark command failed");
        }
        print_json_with(&report, verbose);
    } else {
        println!("mp doctor --timing (template: rust)");
        println!(
            "  cold  new={} ms  check={} ms  total={} ms  (ok={})",
            cold.new_ms, cold.check_ms, cold.total_ms, cold.ok
        );
        println!(
            "  warm  new={} ms  check={} ms  total={} ms  (ok={})",
            warm.new_ms, warm.check_ms, warm.total_ms, warm.ok
        );
        println!("  check speedup: {speedup_x:.2}x  sccache={sccache}");
    }

    Ok(if ok { 0 } else { EXIT_TOOLCHAIN })
}

fn measure_run(
    exe: &Path,
    engine_root: &Path,
    project_dir: &Path,
    target_dir: &Path,
    cold: bool,
) -> Result<RunSample, CliError> {
    let t_new = Instant::now();
    let new_out = Command::new(exe)
        .arg("--engine-path")
        .arg(engine_root)
        .args(["new"])
        .arg(project_dir)
        .args(["--template", "rust", "--json"])
        .output()
        .map_err(|e| CliError::toolchain(format!("failed to run mp new: {e}")))?;
    let new_ms = t_new.elapsed().as_millis() as u64;
    if !new_out.status.success() {
        return Ok(RunSample {
            new_ms,
            check_ms: 0,
            total_ms: new_ms,
            ok: false,
        });
    }

    let t_check = Instant::now();
    let mut cmd = Command::new(exe);
    cmd.args(["check"])
        .arg(project_dir)
        .args(["--skip-snap", "--json"])
        .env("CARGO_TARGET_DIR", target_dir);
    if cold {
        cmd.env("MP_NO_SHARED_CACHE", "1");
    }
    let check_out = cmd
        .output()
        .map_err(|e| CliError::toolchain(format!("failed to run mp check: {e}")))?;
    let check_ms = t_check.elapsed().as_millis() as u64;
    Ok(RunSample {
        new_ms,
        check_ms,
        total_ms: new_ms + check_ms,
        ok: check_out.status.success(),
    })
}
