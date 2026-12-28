//! Deterministic headless monkey fuzzer with bounded ddmin shrinking (`mp fuzz`).

use std::path::Path;

use mp_runtime::{InputEvent, InputScript, MAX_SIM_TICKS};
use mp_tools::fuzz::{FuzzFault, MAX_SHRINK_PROBES, ddmin_shrink};
use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json, print_json_verbose};

#[path = "fuzz_command/exec.rs"]
mod exec;

use exec::{MonkeyStep, collect_hit_rects, generate_steps, run_with_detectors};

pub struct FuzzOptions<'a> {
    pub path: &'a Path,
    pub ticks: u64,
    pub seed: u64,
    pub max_modal_stall: u64,
    pub date: Option<&'a str>,
    pub repro_out: Option<&'a Path>,
    pub json_output: bool,
    pub verbose: bool,
}

/// Entry point for `mp fuzz <PATH>`.
pub fn run(opts: FuzzOptions<'_>) -> Result<u8, CliError> {
    if opts.ticks > MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--ticks {} exceeds maximum of {MAX_SIM_TICKS} ticks",
            opts.ticks
        )));
    }
    if opts.max_modal_stall == 0 {
        return Err(CliError::validation(
            "--max-modal-stall must be greater than zero",
        ));
    }
    let resolved;
    let scene_path = if opts.path.is_dir() {
        resolved = crate::project::resolve_scene(opts.path)?;
        resolved.as_path()
    } else {
        opts.path
    };
    if let Some((root, package)) = crate::project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".into(),
            crate::absolute_path(scene_path)?.display().to_string(),
            "--ticks".into(),
            opts.ticks.to_string(),
            "--seed".into(),
            opts.seed.to_string(),
            "--max-modal-stall".into(),
            opts.max_modal_stall.to_string(),
        ];
        if let Some(d) = opts.date {
            args.extend(["--date".into(), d.into()]);
        }
        if let Some(out) = opts.repro_out {
            args.extend([
                "--repro-out".into(),
                crate::absolute_path(out)?.display().to_string(),
            ]);
        }
        if opts.json_output {
            args.push("--json".into());
        }
        if opts.verbose {
            args.push("--verbose".into());
        }
        return crate::run_compiled(&root, &package, "fuzz", args);
    }

    let date_text = opts.date.unwrap_or("2026-01-01");
    let mut app = crate::load_snap_app(scene_path, 0, Some(opts.seed), Some(date_text))?;
    let canvas = app.canvas_size();
    let hit_rects = collect_hit_rects(&app, canvas);
    let steps = generate_steps(opts.seed, opts.ticks, canvas, &hit_rects);
    let fault = run_with_detectors(&mut app, &steps, opts.ticks, opts.max_modal_stall);
    let ticks_run = fault.as_ref().map(|f| f.tick).unwrap_or(opts.ticks);
    let shrunk_events = match &fault {
        Some(f) => shrink_and_write(
            scene_path,
            opts.seed,
            date_text,
            &steps,
            f,
            opts.max_modal_stall,
            opts.repro_out,
        )?,
        None => Vec::new(),
    };
    let ok = fault.is_none();
    if opts.json_output {
        let mut value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "seed": opts.seed,
            "ticks_run": ticks_run,
            "fault": fault,
            "repro_events": shrunk_events,
        });
        if let (false, Some(out)) = (ok, opts.repro_out) {
            value["repro_out"] = json!(out.display().to_string());
        }
        if opts.verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
    } else if let Some(ref f) = fault {
        println!(
            "fuzz FAULT [{:?}] at tick {} ({} repro event(s)): {}",
            f.kind,
            f.tick,
            shrunk_events.len(),
            f.message
        );
    } else {
        println!("fuzz ok: {ticks_run} ticks, seed {}", opts.seed);
    }
    Ok(if ok { 0 } else { EXIT_VALIDATION })
}

fn shrink_and_write(
    scene_path: &Path,
    seed: u64,
    date_text: &str,
    steps: &[MonkeyStep],
    fault: &FuzzFault,
    max_modal_stall: u64,
    repro_out: Option<&Path>,
) -> Result<Vec<InputEvent>, CliError> {
    let prefix: Vec<MonkeyStep> = steps
        .iter()
        .filter(|s| s.tick <= fault.tick)
        .cloned()
        .collect();
    let target_kind = fault.kind;
    let shrunk = ddmin_shrink(&prefix, MAX_SHRINK_PROBES, |cand| {
        let Ok(mut probe_app) = crate::load_snap_app(scene_path, 0, Some(seed), Some(date_text))
        else {
            return false;
        };
        run_with_detectors(&mut probe_app, cand, fault.tick, max_modal_stall)
            .is_some_and(|pf| pf.kind == target_kind)
    });
    let held: Vec<mp_runtime::HeldInput> = shrunk
        .iter()
        .filter(|s| s.back)
        .map(|s| mp_runtime::HeldInput {
            start_tick: s.tick,
            end_tick: s.tick,
            action: "cancel".to_owned(),
            x: None,
            y: None,
        })
        .collect();
    let flat: Vec<InputEvent> = shrunk.into_iter().flat_map(|s| s.events).collect();
    if let Some(out) = repro_out {
        let script = InputScript {
            events: flat.clone(),
            held,
            seed: Some(seed),
            date: Some(date_text.to_owned()),
            insets: None,
            ..InputScript::default()
        };
        let text = script
            .to_json_pretty()
            .map_err(|e| CliError::validation(e.to_string()))?;
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| CliError::asset(format!("could not create dir: {e}")))?;
        }
        std::fs::write(out, text)
            .map_err(|e| CliError::asset(format!("could not write {}: {e}", out.display())))?;
    }
    Ok(flat)
}
