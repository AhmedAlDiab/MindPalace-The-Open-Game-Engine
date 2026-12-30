//! Deterministic tick-window scrubber and causal state diff (`mp rewind`).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, replay::Replay};
use serde_json::json;

use crate::diagnostic::{RunOptions, parse_date, read_input_script};
use crate::{CliError, project};

mod frames;
use frames::{build_frames, fit_rewind_json, render_snap, resolve_watch_id, validate_snap_out};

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
    /// Optional explicit tick pair `(tick_a, tick_b)` to emit a compact state diff.
    pub diff: Option<(u64, u64)>,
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
    let max_tick = options
        .diff
        .map_or(options.at, |(a, b)| options.at.max(a).max(b));
    let mut wanted: BTreeSet<u64> = ticks.iter().copied().collect();
    if let Some((a, b)) = options.diff {
        wanted.insert(a);
        wanted.insert(b);
    }
    let mut replay = Replay::new(&mut app, script);
    let mut snapshots = Vec::with_capacity(wanted.len());
    if wanted.contains(&0) {
        snapshots.push((0, app.snapshot()));
    }
    for tick in 1..=max_tick {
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
    if let Some((tick_a, tick_b)) = options.diff {
        let snap_a = snapshots.iter().find(|(t, _)| *t == tick_a).map(|(_, s)| s);
        let snap_b = snapshots.iter().find(|(t, _)| *t == tick_b).map(|(_, s)| s);
        if let (Some(a), Some(b)) = (snap_a, snap_b) {
            let d = crate::diagnostic::diff_snapshots(a, b);
            payload["diff"] = json!({
                "from": tick_a,
                "to": tick_b,
                "changed": d.total > 0,
                "total": d.total,
                "first": d.first,
            });
        }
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
    if out.is_empty() {
        out.push(target);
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

#[cfg(test)]
mod tests {
    use super::sampled_ticks;

    #[test]
    fn window_one_at_tick_zero_includes_tick_zero() {
        assert_eq!(sampled_ticks(0, 1, 1), vec![0]);
        assert_eq!(sampled_ticks(10, 1, 1), vec![10]);
        assert_eq!(sampled_ticks(10, 3, 4), vec![2, 6, 10]);
    }
}
