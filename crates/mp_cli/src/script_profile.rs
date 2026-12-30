//! `mp script profile`: deterministic Luau per-tick instruction-budget profiler.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, replay::Replay};
use serde_json::json;

use crate::diagnostic::{parse_date, read_input_script};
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
    let input_script = match opts.input.as_deref().map(read_input_script).transpose() {
        Ok(s) => s,
        Err(err) => return fail_asset(&opts, err.message),
    };

    let script_dir = script_path.parent().unwrap_or_else(|| Path::new("."));
    let project_root = mp_platform::assets::find_project_root(script_dir).or_else(|| {
        if opts.path.is_dir()
            && (opts.path.join("mindpalace.toml").is_file()
                || opts.path.join("scenes/main.scene.json").is_file())
        {
            Some(opts.path.clone())
        } else {
            None
        }
    });
    let manifest = project_root
        .as_deref()
        .and_then(|r| crate::manifest::Manifest::load(r).ok());
    let sim = manifest.as_ref().and_then(|m| m.sim.as_ref());

    let seed = opts
        .seed
        .or_else(|| input_script.as_ref().and_then(|s| s.seed))
        .or_else(|| sim.map(|s| s.default_seed))
        .unwrap_or(0);
    let date = match parse_date(
        opts.date
            .as_deref()
            .or_else(|| input_script.as_ref().and_then(|s| s.date.as_deref()))
            .or_else(|| sim.and_then(|s| s.default_date.as_deref())),
    ) {
        Ok(d) => d,
        Err(err) => return fail_asset(&opts, err.message),
    };

    let cfg = mp_script::ScriptConfig {
        seed,
        root_dir: project_root
            .clone()
            .or_else(|| Some(script_dir.to_path_buf())),
        ..mp_script::ScriptConfig::default()
    };

    let name = script_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("main.luau");
    let plugin = mp_script::ScriptPlugin::from_source(name, source, cfg);
    let mut app = match build_app(project_root.as_deref(), seed, &plugin) {
        Ok(a) => a,
        Err(msg) => return fail_asset(&opts, msg),
    };
    app.set_utc_date_override(Some(date));

    let limit = app.script_instruction_limit();
    let mut replay = Replay::new(&mut app, input_script);
    let mut samples = Vec::with_capacity(opts.ticks as usize);
    let mut script_errors = 0u64;
    let mut first_error: Option<(u64, String)> = app.script_error().map(|msg| (0, msg.to_owned()));
    let mut peak = 0u32;
    let mut peak_tick = 1u64;

    for tick in 1..=opts.ticks {
        replay.step(&mut app);
        if app.last_tick_script_had_error() {
            script_errors += 1;
            if first_error.is_none()
                && let Some(err) = app.script_error()
            {
                first_error = Some((tick, err.to_owned()));
            }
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

    let mut payload = json!({
        "ok": !over_budget,
        "ticks": opts.ticks,
        "date": format!("{:04}-{:02}-{:02}", date.0, date.1, date.2),
        "instruction_limit": limit,
        "min_instructions": min_ins,
        "avg_instructions": avg_ins,
        "p95_instructions": p95_ins,
        "max_instructions": peak,
        "peak_tick": peak_tick,
        "watchdog_headroom_pct": headroom_pct,
        "script_errors": script_errors,
        "first_error": first_error.as_ref().map(|(tick, message)| json!({
            "tick": tick,
            "message": message,
        })),
        "dropped_commands": app.ui_mutations().dropped(),
        "state_hash": state_hash,
        "over_budget": over_budget,
    });
    if over_budget {
        crate::failure_fields(
            &mut payload,
            EXIT_DIVERGENCE,
            "script instruction budget exceeded",
        );
    }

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
        if let Some((tick, message)) = &first_error {
            println!("first_error (tick {tick}): {message}");
        }
    }

    if over_budget {
        Ok(EXIT_DIVERGENCE)
    } else {
        Ok(0)
    }
}

fn build_app(
    project_root: Option<&Path>,
    seed: u64,
    plugin: &mp_script::ScriptPlugin,
) -> Result<GameApp, String> {
    if let Some(root) = project_root
        && (root.join("mindpalace.toml").is_file() || root.join("scenes/main.scene.json").is_file())
        && let Ok(scene_path) = crate::project::resolve_scene(root)
    {
        let scene = crate::project::load_scene(&scene_path).map_err(|e| e.message)?;
        return GameApp::from_scene_with_source_and_plugin(
            scene,
            seed,
            Arc::new(FsAssetSource::new(root.to_path_buf())),
            scene_path,
            plugin,
        )
        .map_err(|e| format!("failed to initialize runtime: {e}"));
    }
    let empty_scene: mp_schema::Scene = serde_json::from_str(
        r#"{"version":1,"name":"profile","canvas":{"width":360,"height":640,"background":[0.0,0.0,0.0,1.0]},"root_entities":[]}"#,
    )
    .map_err(|err| format!("failed to build empty scene: {err}"))?;
    GameApp::from_scene_with_plugin(empty_scene, seed, plugin)
        .map_err(|err| format!("failed to initialize runtime: {err}"))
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
