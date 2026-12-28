//! Unified numeric verification gate (`mp verify [PATH]`).

use std::path::{Path, PathBuf};

use mp_tools::png_ops::{PngImage, diff_rgba, read_png};
use serde_json::{Value, json};

use crate::{
    CliError, EXIT_DIVERGENCE, EXIT_VALIDATION, manifest, print_json_with, project, sim_date,
};

mod audio_bank;
mod checks;
mod render;

use checks::{evaluate_logs, fnv1a_image_hex};
pub(crate) use render::LayerMode;

pub(crate) struct VerifyOptions {
    pub path: PathBuf,
    pub tick: u64,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub golden: Option<PathBuf>,
    pub tolerance: f64,
    pub update: bool,
    pub layer_mode: LayerMode,
    pub expect_hash: Option<String>,
    pub expect_audio_hash: Option<String>,
    pub expect_logs: Vec<String>,
    pub forbid_logs: Vec<String>,
    pub json: bool,
    pub verbose: bool,
}

pub(crate) fn run(opts: VerifyOptions) -> Result<u8, CliError> {
    if opts.tick > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--tick {} exceeds maximum of {} ticks",
            opts.tick,
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    if !opts.tolerance.is_finite() || !(0.0..=100.0).contains(&opts.tolerance) {
        return Err(CliError::validation(
            "--tolerance must be a finite percentage in 0.0..=100.0",
        ));
    }
    if let Some(w) = opts.width
        && !(1..=16_384).contains(&w)
    {
        return Err(CliError::validation(format!(
            "--width {w} is outside 1..=16384"
        )));
    }
    if let Some(h) = opts.height
        && !(1..=16_384).contains(&h)
    {
        return Err(CliError::validation(format!(
            "--height {h} is outside 1..=16384"
        )));
    }

    let scene_path = project::resolve_scene(&opts.path)?;
    let root = mp_platform::assets::project_root(&scene_path);
    let settings = manifest::Manifest::for_input(&scene_path)?;
    let script = opts
        .input
        .as_deref()
        .map(crate::diagnostic::read_input_script)
        .transpose()?;
    let seed = mp_tools::launch_defaults::effective_seed(
        opts.seed.or_else(|| script.as_ref().and_then(|s| s.seed)),
        settings.sim.as_ref(),
    );
    let date = sim_date(
        opts.date.as_deref(),
        script.as_ref().and_then(|s| s.date.as_deref()),
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    let golden_abs = resolve_golden_path(&root, &scene_path, opts.tick, opts.layer_mode, &opts)?;
    let scene_display = display_rel(&root, &scene_path);
    let golden_display = display_rel(&root, &golden_abs);

    let script_check_json = if settings.features.scripting {
        let require = crate::script_check::env_requires_luau_analyzer();
        let (code, stage, luau_stage) =
            crate::script_check::run_script_stage_with_options(&root, opts.verbose, require);
        let summary = json!({
            "stage": stage,
            "luau_analyze": luau_stage,
        });
        if code != 0 {
            let msg = if code == crate::EXIT_TOOLCHAIN {
                "luau-analyze not installed (required by MP_REQUIRE_LUAU_ANALYZER=1)"
            } else {
                "script check failed"
            };
            return emit_failure(&opts, code, msg, Some(summary));
        }
        Some(summary)
    } else {
        None
    };

    let frame = render::capture_frame(&render::CaptureRequest {
        scene_path: &scene_path,
        tick: opts.tick,
        seed,
        date,
        input_path: opts.input.as_deref(),
        script,
        width: opts.width,
        height: opts.height,
        layer_mode: opts.layer_mode,
    })?;

    if frame.non_background_pixels == 0 {
        let msg = format!(
            "rendered frame is blank ({}x{}, 0 non-background px)",
            frame.image.width, frame.image.height
        );
        return emit_failure(&opts, EXIT_VALIDATION, &msg, None);
    }

    let image_hash = fnv1a_image_hex(&frame.image);
    let log_checks = evaluate_logs(&frame.logs, &opts.expect_logs, &opts.forbid_logs);
    let hash_mismatch = opts
        .expect_hash
        .as_deref()
        .is_some_and(|exp| frame.state_hash != exp);
    let audio_hash_mismatch = opts
        .expect_audio_hash
        .as_deref()
        .is_some_and(|exp| frame.audio_hash != exp);
    let assertions_ok = !hash_mismatch && !audio_hash_mismatch && log_checks.ok;

    let golden = if opts.update && !assertions_ok && !golden_abs.exists() {
        GoldenOutcome {
            updated: false,
            diff_pct: 0.0,
            changed_pixels: 0,
            dirty_bbox: None,
            error: None,
        }
    } else {
        compare_or_update_golden(
            &golden_abs,
            &frame.image,
            opts.tolerance,
            opts.update && assertions_ok,
        )?
    };
    let (updated, diff_pct, changed_pixels, dirty_bbox, golden_err) = (
        golden.updated,
        golden.diff_pct,
        golden.changed_pixels,
        golden.dirty_bbox,
        golden.error,
    );

    let (ok, exit_code, error_msg) = if hash_mismatch {
        let exp = opts.expect_hash.as_deref().unwrap_or("");
        (
            false,
            EXIT_DIVERGENCE,
            Some(format!(
                "state_hash mismatch: expected {exp}, got {}",
                frame.state_hash
            )),
        )
    } else if audio_hash_mismatch {
        let exp = opts.expect_audio_hash.as_deref().unwrap_or("");
        (
            false,
            EXIT_DIVERGENCE,
            Some(format!(
                "audio_hash mismatch: expected {exp}, got {}",
                frame.audio_hash
            )),
        )
    } else if !log_checks.ok {
        (false, EXIT_DIVERGENCE, Some(log_checks.failure_message()))
    } else if let Some(msg) = golden_err {
        (false, EXIT_DIVERGENCE, Some(msg))
    } else {
        (true, 0, None)
    };

    let mut report = json!({
        "ok": ok,
        "command": "verify",
        "scene": scene_display,
        "tick": opts.tick,
        "seed": seed,
        "layer_mode": opts.layer_mode.as_str(),
        "state_hash": frame.state_hash,
        "image_hash": image_hash,
        "audio_hash": frame.audio_hash,
        "audio_peak": frame.audio_peak,
        "audio_clipped": frame.audio_clipped,
        "golden_path": golden_display,
        "updated": updated,
        "diff_pct": diff_pct,
        "tolerance_pct": opts.tolerance,
        "changed_pixels": changed_pixels,
        "dirty_bbox": dirty_bbox,
        "log_checks": log_checks.to_json(),
    });
    if let Some(script_check) = script_check_json {
        if ok
            && script_check
                .get("luau_analyze")
                .and_then(|v| v.get("skipped"))
                .and_then(Value::as_bool)
                == Some(true)
        {
            crate::stage_guard::assert_skipped_stages_declared(&script_check, &["luau_analyze"])?;
        }
        report["script_check"] = script_check;
    }
    if let Some(msg) = &error_msg {
        report["exit_code"] = json!(exit_code);
        report["error"] = json!(msg);
    }

    if opts.json {
        print_json_with(&report, opts.verbose);
    } else if ok {
        println!(
            "verify ok: {} ({}, hash={}, img={}, diff={:.4}%{})",
            scene_display,
            opts.layer_mode.as_str(),
            frame.state_hash,
            image_hash,
            diff_pct,
            if updated { ", updated" } else { "" }
        );
    } else {
        eprintln!(
            "verify failed: {} (exit {exit_code})",
            error_msg.as_deref().unwrap_or("divergence")
        );
    }
    Ok(exit_code)
}

struct GoldenOutcome {
    updated: bool,
    diff_pct: f64,
    changed_pixels: u64,
    dirty_bbox: Option<[u32; 4]>,
    error: Option<String>,
}

fn compare_or_update_golden(
    golden_abs: &Path,
    actual: &PngImage,
    tolerance_pct: f64,
    update: bool,
) -> Result<GoldenOutcome, CliError> {
    if update {
        if let Some(parent) = golden_abs.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                CliError::asset(format!("could not create {}: {e}", parent.display()))
            })?;
        }
        mp_tools::write_png(golden_abs, actual.width, actual.height, &actual.rgba).map_err(
            |e| CliError::asset(format!("could not write {}: {e}", golden_abs.display())),
        )?;
        return Ok(GoldenOutcome {
            updated: true,
            diff_pct: 0.0,
            changed_pixels: 0,
            dirty_bbox: None,
            error: None,
        });
    }
    let golden = read_png(golden_abs).map_err(|e| match golden_abs.try_exists() {
        Ok(false) => CliError::asset(format!(
            "golden PNG missing: {} (run `mp verify --update` to create it)",
            golden_abs.display()
        )),
        _ => CliError::validation(e),
    })?;
    let diff = diff_rgba(actual, &golden, 1).map_err(CliError::validation)?;
    let error = (diff.changed_pct > tolerance_pct).then(|| {
        format!(
            "pixel diff {:.4}% exceeds tolerance {:.4}% ({} changed px)",
            diff.changed_pct, tolerance_pct, diff.changed_pixels
        )
    });
    Ok(GoldenOutcome {
        updated: false,
        diff_pct: diff.changed_pct,
        changed_pixels: diff.changed_pixels,
        dirty_bbox: diff.dirty_bbox,
        error,
    })
}

fn resolve_golden_path(
    root: &Path,
    scene_path: &Path,
    tick: u64,
    layer_mode: LayerMode,
    opts: &VerifyOptions,
) -> Result<PathBuf, CliError> {
    if let Some(explicit) = &opts.golden {
        if explicit.is_absolute() {
            return Ok(explicit.clone());
        }
        let raw = explicit
            .to_str()
            .ok_or_else(|| CliError::validation("--golden path must be valid UTF-8"))?;
        let rel = mp_platform::assets::resolve_within(root, Path::new(""), raw)
            .map_err(|e| CliError::validation(format!("invalid --golden path: {e}")))?;
        return Ok(root.join(rel));
    }
    let raw_name = scene_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("main");
    let stem = raw_name
        .strip_suffix(".scene.json")
        .or_else(|| raw_name.strip_suffix(".scene3d.json"))
        .or_else(|| raw_name.strip_suffix(".json"))
        .unwrap_or(raw_name);
    Ok(root
        .join("goldens")
        .join(format!("{stem}_t{tick}_{}.png", layer_mode.as_str())))
}

fn display_rel(root: &Path, path: &Path) -> String {
    let shown = path.strip_prefix(root).unwrap_or(path);
    shown.to_string_lossy().replace('\\', "/")
}

fn emit_failure(
    opts: &VerifyOptions,
    code: u8,
    message: &str,
    extra: Option<Value>,
) -> Result<u8, CliError> {
    if opts.json {
        let mut value = json!({
            "ok": false,
            "command": "verify",
            "exit_code": code,
            "error": message,
        });
        if let Some(extra) = extra {
            value["detail"] = extra;
        }
        print_json_with(&value, opts.verbose);
    } else {
        eprintln!("verify failed: {message}");
    }
    Ok(code)
}
