//! `mp script profile`: deterministic Luau per-tick instruction-budget profiler.

use std::path::{Path, PathBuf};

use mp_runtime::GameApp;
use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, print_json_with};

/// Maximum JSON stdout size enforced for `mp script profile --json`.
pub const MAX_PROFILE_JSON_BYTES: usize = 8_192;

/// Minimum allowed `--ticks` value.
pub const MIN_PROFILE_TICKS: u64 = 1;

/// Maximum allowed `--ticks` value.
pub const MAX_PROFILE_TICKS: u64 = 10_000;

/// Options for `mp script profile`.
pub struct ScriptProfileOptions {
    pub path: PathBuf,
    pub ticks: u64,
    pub seed: Option<u64>,
    pub date: Option<String>,
    pub input: Option<PathBuf>,
    pub max_instructions: Option<u32>,
    pub json: bool,
    pub verbose: bool,
}

/// Run the deterministic Luau instruction-budget profiler.
pub fn run(opts: ScriptProfileOptions) -> Result<u8, CliError> {
    if opts.ticks < MIN_PROFILE_TICKS || opts.ticks > MAX_PROFILE_TICKS {
        return fail_asset(
            &opts,
            format!(
                "--ticks must be in {MIN_PROFILE_TICKS}..={MAX_PROFILE_TICKS}, got {}",
                opts.ticks
            ),
        );
    }

    let script_path = match resolve_script_path(&opts.path) {
        Ok(p) => p,
        Err(msg) => return fail_asset(&opts, msg),
    };
    let source = match std::fs::read_to_string(&script_path) {
        Ok(s) => s,
        Err(err) => {
            return fail_asset(
                &opts,
                format!("could not read script {}: {err}", script_path.display()),
            );
        }
    };
    let script_dir = script_path.parent().unwrap_or_else(|| Path::new("."));
    let root_dir = mp_platform::assets::find_project_root(script_dir)
        .or_else(|| Some(script_dir.to_path_buf()));

    let seed = opts.seed.unwrap_or_else(|| {
        root_dir
            .as_deref()
            .and_then(|r| crate::manifest::Manifest::load(r).ok())
            .and_then(|m| m.sim.map(|s| s.default_seed))
            .unwrap_or(0)
    });

    let _ = &opts.date;
    let _ = &opts.input;

    let cfg = mp_script::ScriptConfig {
        seed,
        root_dir,
        ..mp_script::ScriptConfig::default()
    };

    let name = script_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("main.luau");
    let plugin = mp_script::ScriptPlugin::from_source(name, source, cfg);
    let empty_scene: mp_schema::Scene = match serde_json::from_str(
        r#"{"version":1,"name":"profile","canvas":{"width":360,"height":640,"background":[0,0,0,255]},"root_entities":[]}"#,
    ) {
        Ok(s) => s,
        Err(err) => return fail_asset(&opts, format!("failed to build empty scene: {err}")),
    };
    let mut app = match GameApp::from_scene_with_plugin(empty_scene, seed, &plugin) {
        Ok(a) => a,
        Err(err) => return fail_asset(&opts, format!("failed to initialize runtime: {err}")),
    };

    let limit = app.script_instruction_limit();
    let mut samples = Vec::with_capacity(opts.ticks as usize);
    let mut script_errors = 0u64;
    let mut peak = 0u32;
    let mut peak_tick = 1u64;

    for tick in 1..=opts.ticks {
        app.step();
        if app.script_error().is_some() {
            script_errors += 1;
        }
        let ins = app.last_tick_script_instructions();
        if ins > peak {
            peak = ins;
            peak_tick = tick;
        }
        samples.push(ins);
    }

    let min_ins = samples.iter().copied().min().unwrap_or(0);
    let sum: u64 = samples.iter().map(|&v| u64::from(v)).sum();
    let avg_ins = if samples.is_empty() {
        0.0
    } else {
        ((sum as f64 / samples.len() as f64) * 100.0).round() / 100.0
    };
    let mut sorted = samples;
    sorted.sort_unstable();
    let p95_idx = ((sorted.len() * 95).div_ceil(100)).saturating_sub(1);
    let p95_ins = sorted.get(p95_idx).copied().unwrap_or(0);

    let headroom_pct = if limit == 0 {
        100.0
    } else {
        let used = (peak as f64 / limit as f64) * 100.0;
        (((100.0 - used).max(0.0)) * 100.0).round() / 100.0
    };
    let over_budget = opts.max_instructions.is_some_and(|cap| peak > cap);
    let state_hash = app.snapshot().state_hash;

    let payload = json!({
        "ok": !over_budget,
        "ticks": opts.ticks,
        "instruction_limit": limit,
        "min_instructions": min_ins,
        "avg_instructions": avg_ins,
        "p95_instructions": p95_ins,
        "max_instructions": peak,
        "peak_tick": peak_tick,
        "watchdog_headroom_pct": headroom_pct,
        "script_errors": script_errors,
        "dropped_commands": 0,
        "state_hash": state_hash,
        "over_budget": over_budget,
    });

    if opts.json {
        let encoded = serde_json::to_string(&payload).unwrap_or_default();
        if !opts.verbose && encoded.len() > MAX_PROFILE_JSON_BYTES {
            return fail_asset(&opts, "profile JSON exceeds 8192 byte ceiling");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "script profile: ticks={} min={} avg={:.2} p95={} max={} (tick {}) limit={} headroom={:.2}% hash={} over_budget={}",
            opts.ticks,
            min_ins,
            avg_ins,
            p95_ins,
            peak,
            peak_tick,
            limit,
            headroom_pct,
            state_hash,
            over_budget
        );
    }

    if over_budget {
        Ok(EXIT_DIVERGENCE)
    } else {
        Ok(0)
    }
}

fn resolve_script_path(input: &Path) -> Result<PathBuf, String> {
    if input.is_file() {
        let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext == "luau" || ext == "lua" {
            return Ok(input.to_path_buf());
        }
        if let Some(parent) = input.parent() {
            let candidate = parent.join("scripts/main.luau");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        return Err(format!("no Luau script found next to {}", input.display()));
    }
    if input.is_dir() {
        for rel in ["scripts/main.luau", "main.luau"] {
            let candidate = input.join(rel);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        return Err(format!(
            "no scripts/main.luau found under {}",
            input.display()
        ));
    }
    Err(format!("script or project not found: {}", input.display()))
}

fn fail_asset(opts: &ScriptProfileOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_ASSET,
                "error": message,
            }),
            opts.verbose,
        );
        Ok(EXIT_ASSET)
    } else {
        Err(CliError::asset(message))
    }
}
