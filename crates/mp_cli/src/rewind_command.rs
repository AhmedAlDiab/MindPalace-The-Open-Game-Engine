//! Deterministic tick-window scrubber and causal state diff (`mp rewind`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::{GameApp, Snapshot, replay::Replay};
use serde_json::{Value, json};

use crate::diagnostic::{RunOptions, diff_snapshots, parse_date, read_input_script};
use crate::{CliError, project, upload_headless_assets};

/// Maximum target tick accepted by `mp rewind`.
pub const MAX_REWIND_TICK: u64 = 100_000;
/// Minimum window length (in sampled ticks).
pub const MIN_WINDOW: u64 = 1;
/// Maximum window length (in sampled ticks).
pub const MAX_WINDOW: u64 = 64;
/// Default window length when `--window` is omitted.
pub const DEFAULT_WINDOW: u64 = 8;
/// Hard byte ceiling on compact JSON output emitted by `mp rewind --json`.
pub const MAX_REWIND_JSON_BYTES: usize = 16_384;

/// Options accepted by [`run`].
pub struct Options {
    /// Project directory or scene JSON path.
    pub path: PathBuf,
    /// Target tick `T` to inspect.
    pub at: u64,
    /// Number of sampled ticks ending at `T` (`1..=64`).
    pub window: u64,
    /// Tick stride between samples (`>= 1`).
    pub step: u64,
    /// Optional input replay JSON path.
    pub input: Option<PathBuf>,
    /// Optional deterministic RNG seed override.
    pub seed: Option<u64>,
    /// Optional UTC date override (`YYYY-MM-DD`).
    pub date: Option<String>,
    /// Optional entity name or numeric id filter for reported diffs.
    pub watch: Option<String>,
    /// Optional output PNG path rendered at target tick `T`.
    pub snap_out: Option<PathBuf>,
    /// Emit machine-readable compact JSON.
    pub json: bool,
    /// Include full frame diffs up to the JSON ceiling.
    pub verbose: bool,
}

/// Execute `mp rewind` and return the process exit code.
pub fn run(options: Options) -> Result<u8, CliError> {
    if !(MIN_WINDOW..=MAX_WINDOW).contains(&options.window) {
        return Err(CliError::asset(format!(
            "--window must be in {MIN_WINDOW}..={MAX_WINDOW}; got {}",
            options.window
        )));
    }
    if options.step == 0 {
        return Err(CliError::asset("--step must be >= 1"));
    }
    if options.at > MAX_REWIND_TICK {
        return Err(CliError::asset(format!(
            "--at exceeds maximum {MAX_REWIND_TICK}; got {}",
            options.at
        )));
    }
    let scene_path = project::resolve_scene(&options.path)?;
    let snap_out = options
        .snap_out
        .as_deref()
        .map(|p| validate_snap_out(&scene_path, p))
        .transpose()?;
    let run_opts = RunOptions {
        scene_path: scene_path.clone(),
        seed: options.seed,
        input: options.input.clone(),
        date: options.date.clone(),
    };
    let (seed, date, mut app, script) = load_app(&run_opts)?;
    let ticks = sampled_ticks(options.at, options.window, options.step);
    let wanted: BTreeSet<u64> = ticks.iter().copied().collect();
    let mut replay = Replay::new(&mut app, script);
    let mut snapshots = Vec::with_capacity(ticks.len());
    if wanted.contains(&0) {
        snapshots.push((0, app.snapshot()));
    }
    for tick in 1..=options.at {
        replay.step(&mut app);
        if wanted.contains(&tick) {
            snapshots.push((tick, app.snapshot()));
        }
    }
    let snap_path = if let Some(out) = snap_out {
        render_snap(&mut app, &out)?;
        Some(
            std::fs::canonicalize(&out)
                .unwrap_or(out)
                .display()
                .to_string(),
        )
    } else {
        None
    };
    let watch_id = options
        .watch
        .as_deref()
        .and_then(|w| resolve_watch_id(&snapshots, w));
    let (frames, first_change_tick) = build_frames(&snapshots, options.watch.as_deref(), watch_id);
    let mut payload = json!({
        "ok": true,
        "command": "rewind",
        "scene": scene_path.display().to_string(),
        "target_tick": options.at,
        "window": options.window,
        "step": options.step,
        "seed": seed,
        "date": format!("{:04}-{:02}-{:02}", date.0, date.1, date.2),
        "first_change_tick": first_change_tick,
        "frames": frames,
        "snap_path": snap_path,
    });
    if let Some(ref w) = options.watch {
        payload["watch"] = json!(w);
    }
    fit_rewind_json(&mut payload);
    if options.json {
        crate::print_json_with(&payload, options.verbose);
    } else {
        println!(
            "rewind target={} window={} step={} seed={} first_change={:?}",
            options.at, options.window, options.step, seed, first_change_tick
        );
        if let Some(arr) = payload["frames"].as_array() {
            for f in arr {
                let tick = f["tick"].as_u64().unwrap_or(0);
                let hash = f["state_hash"].as_str().unwrap_or("");
                let changed = f["changed"].as_bool().unwrap_or(false);
                let count = f["diff"].as_array().map_or(0, Vec::len);
                println!("  tick {tick} hash={hash} changed={changed} diffs={count}");
            }
        }
    }
    Ok(0)
}

fn sampled_ticks(target: u64, window: u64, step: u64) -> Vec<u64> {
    let mut out = Vec::new();
    for i in 0..window {
        let Some(offset) = i.checked_mul(step) else {
            break;
        };
        if offset > target {
            break;
        }
        out.push(target - offset);
    }
    out.reverse();
    out
}

type LoadedApp = (
    u64,
    (i32, u32, u32),
    GameApp,
    Option<mp_runtime::InputScript>,
);

fn load_app(options: &RunOptions) -> Result<LoadedApp, CliError> {
    let script = options
        .input
        .as_deref()
        .map(read_input_script)
        .transpose()?;
    let settings = mp_tools::launch_defaults::LaunchDefaults::load(&options.scene_path)
        .map_err(CliError::validation)?;
    let seed = mp_tools::launch_defaults::effective_seed(
        options
            .seed
            .or_else(|| script.as_ref().and_then(|s| s.seed)),
        settings.sim.as_ref(),
    );
    let date = parse_date(
        options
            .date
            .as_deref()
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref()))
            .or_else(|| {
                settings
                    .sim
                    .as_ref()
                    .and_then(|sim| sim.default_date.as_deref())
            }),
    )?;
    let scene = project::load_scene(&options.scene_path)?;
    let mut app = GameApp::from_scene_with_source(
        scene,
        seed,
        Arc::new(FsAssetSource::new(mp_platform::assets::project_root(
            &options.scene_path,
        ))),
        options.scene_path.clone(),
    )
    .map_err(|e| CliError::validation(e.to_string()))?;
    app.set_utc_date_override(Some(date));
    Ok((seed, date, app, script))
}

fn resolve_watch_id(snapshots: &[(u64, Snapshot)], watch: &str) -> Option<u64> {
    let trimmed = watch.strip_prefix('#').unwrap_or(watch);
    if let Ok(id) = trimmed.parse::<u64>() {
        return Some(id);
    }
    snapshots.iter().find_map(|(_, snap)| {
        snap.entities
            .iter()
            .find(|e| e.name.as_deref() == Some(watch))
            .map(|e| e.id)
    })
}

fn build_frames(
    snapshots: &[(u64, Snapshot)],
    watch: Option<&str>,
    watch_id: Option<u64>,
) -> (Vec<Value>, Option<u64>) {
    let mut frames = Vec::with_capacity(snapshots.len());
    let mut first_change_tick: Option<u64> = None;
    let mut prev: Option<Snapshot> = None;
    for (tick, snap) in snapshots {
        let filtered = if watch.is_some() {
            Snapshot {
                state_hash: snap.state_hash.clone(),
                entities: watch_id
                    .map(|id| {
                        snap.entities
                            .iter()
                            .filter(|e| e.id == id)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default(),
                ..snap.clone()
            }
        } else {
            snap.clone()
        };
        let (total, diff) = if let Some(ref p) = prev {
            let d = diff_snapshots(p, &filtered);
            let items: Vec<Value> = d
                .first
                .into_iter()
                .map(|first| serde_json::to_value(first).unwrap_or(Value::Null))
                .collect();
            (d.total, items)
        } else {
            (0, Vec::new())
        };
        let changed = total > 0;
        if changed && first_change_tick.is_none() {
            first_change_tick = Some(*tick);
        }
        frames.push(json!({
            "tick": *tick, "state_hash": snap.state_hash, "changed": changed, "diff": diff,
        }));
        prev = Some(filtered);
    }
    (frames, first_change_tick)
}

fn fit_rewind_json(payload: &mut Value) {
    if serde_json::to_string(payload).is_ok_and(|s| s.len() <= MAX_REWIND_JSON_BYTES) {
        return;
    }
    if let Some(frames) = payload.get_mut("frames").and_then(Value::as_array_mut) {
        for f in frames.iter_mut() {
            if let Some(d) = f.get_mut("diff").and_then(Value::as_array_mut) {
                d.truncate(4);
            }
        }
        payload["truncated"] = json!(true);
    }
    if serde_json::to_string(payload).is_ok_and(|s| s.len() > MAX_REWIND_JSON_BYTES)
        && let Some(frames) = payload.get_mut("frames").and_then(Value::as_array_mut)
    {
        for f in frames.iter_mut() {
            if let Some(d) = f.get_mut("diff").and_then(Value::as_array_mut) {
                d.clear();
            }
        }
    }
}

fn validate_snap_out(scene_path: &Path, raw: &Path) -> Result<PathBuf, CliError> {
    if raw
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(CliError::asset(format!(
            "--snap-out must not traverse parent directories: {}",
            raw.display()
        )));
    }
    let root = mp_platform::assets::project_root(scene_path);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    if let Some(parent) = candidate.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    Ok(candidate)
}

fn render_snap(app: &mut GameApp, out: &Path) -> Result<(), CliError> {
    let canvas = &app.scene().canvas;
    let (width, height) = (canvas.width.max(1), canvas.height.max(1));
    let mut renderer = HeadlessRenderer::new(width, height)
        .map_err(|e| CliError::toolchain(format!("headless renderer init failed: {e}")))?;
    let _textures = upload_headless_assets(app, &mut renderer)?;
    let viewport = Some(fit_viewport(width, height, width as f32 / height as f32));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        (width, height),
        app.camera_view(),
        viewport,
    );
    let rgba = renderer
        .read_rgba()
        .map_err(|e| CliError::toolchain(format!("headless readback failed: {e}")))?;
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", out.display())))
}
