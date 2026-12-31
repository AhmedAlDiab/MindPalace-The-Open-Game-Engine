//! Compiled-runner entry point for `playtest`.

use std::path::Path;

use mp_render_2d::HeadlessRenderer;
use mp_runtime::GamePlugin;
use serde_json::json;

use crate::host::{
    Args, EXIT_DIVERGENCE, EXIT_VALIDATION, RunnerError, SIM_DEFAULT_DATE, create_output_parent,
    load_app_with_plugin, load_scene, print_json_capped, read_input_script, render, validate_ticks,
};

mod oracle;
mod snapshot;

use oracle::{consumed_input_json, step_oracle, tracked_json};

pub(crate) fn run_playtest<G: GamePlugin + Default>(args: &Args) -> Result<(), RunnerError> {
    if args.value("--scene").is_none()
        && args.value("--path").is_none()
        && args.positional.is_none()
    {
        return Err(RunnerError::validation(
            "playtest requires --scene FILE or PATH",
        ));
    }
    let scene_path = crate::host::scene_path(args)?;
    let ticks = validate_ticks("--ticks", args.number("--ticks", 600u64)?)?;
    let stuck_window = args.number("--stuck-window", 120u64)?;
    if stuck_window == 0 {
        return Err(RunnerError::validation("--stuck-window must be >= 1"));
    }
    let scene = load_scene(&scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = args.number("--width", canvas.0)?;
    let height = args.number("--height", canvas.1)?;
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(RunnerError::validation(format!(
            "playtest size {width}x{height} is outside 1..=16384"
        )));
    }
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&scene_path)
        .map_err(RunnerError::validation)?;
    let script = args.value("--input").map(read_input_script).transpose()?;
    let stuck_window = script
        .as_ref()
        .and_then(|s| s.stuck_window)
        .unwrap_or(stuck_window);
    let stuck_threshold_px = script
        .as_ref()
        .and_then(|s| s.stuck_threshold_px)
        .unwrap_or(oracle::DEFAULT_THRESHOLD_PX);
    if stuck_window == 0 {
        return Err(RunnerError::validation("--stuck-window must be >= 1"));
    }
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|s| s.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let date_text = args
        .value("--date")
        .or_else(|| script.as_ref().and_then(|s| s.date.as_deref()))
        .or_else(|| {
            defaults
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref())
        });
    let date = match date_text {
        Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            RunnerError::validation(format!("invalid --date {text}: expected YYYY-MM-DD"))
        })?,
        None => SIM_DEFAULT_DATE,
    };
    let out = args.value("--out").unwrap_or("playtest.png");
    let non_spatial = args.flag("--non-spatial");
    let plugin = G::default();
    let mut app = load_app_with_plugin(scene_path.clone(), scene, seed, &plugin)?;
    app.set_utc_date_override(Some(date));
    let mut restore_counts: Option<snapshot::RestoreCounts> = None;
    if let Some(from_arg) = args.value("--from") {
        if let Ok(start_tick) = from_arg.parse::<u64>() {
            app.run_ticks(validate_ticks("--from", start_tick)?);
        } else {
            let text = std::fs::read_to_string(from_arg).map_err(|e| {
                RunnerError::asset(format!("could not read --from snapshot {from_arg}: {e}"))
            })?;
            let snap: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                RunnerError::validation(format!("invalid --from snapshot {from_arg}: {e}"))
            })?;
            restore_counts =
                Some(snapshot::restore_snapshot(&mut app, &snap).map_err(RunnerError::validation)?);
        }
    }

    let report_data = step_oracle(
        &mut app,
        script,
        ticks,
        stuck_window,
        stuck_threshold_px,
        args.value("--entity"),
        non_spatial,
    );
    let outcome = report_data.outcome;
    let stuck_kind = report_data.stuck_kind;
    let reason = report_data.reason;
    let final_snap = app.snapshot();
    let mut renderer =
        HeadlessRenderer::new(width, height).map_err(|e| RunnerError::toolchain(e.to_string()))?;
    let (rgba, _) = render::render_snapshot(
        &mut app,
        &plugin,
        args,
        &mut renderer,
        (width, height),
        render::LayerMode::All,
    )?;
    let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
    create_output_parent(Path::new(out))?;
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|e| RunnerError::asset(format!("could not write {out}: {e}")))?;
    if stats.non_background == 0 {
        let message =
            format!("rendered playtest frame is blank ({width}x{height}, 0 non-background px)");
        if args.flag("--json") {
            print_json_capped(
                &json!({
                    "ok": false,
                    "command": "playtest",
                    "exit_code": EXIT_VALIDATION,
                    "scene": scene_path.display().to_string(),
                    "out": out,
                    "error": message,
                }),
                args.flag("--verbose"),
            );
        }
        return Err(RunnerError::validation(message).reported_if(args.flag("--json")));
    }

    let failed = matches!(outcome, "lost" | "stuck");
    let mut value = json!({
        "ok": !failed,
        "command": "playtest",
        "scene": scene_path.display().to_string(),
        "outcome": outcome,
        "stuck_kind": stuck_kind,
        "reason": reason,
        "stagnation_reason": report_data.stagnation_reason,
        "last_consumed_input": consumed_input_json(report_data.last_consumed_input.as_ref()),
        "tick": final_snap.tick,
        "max_ticks": ticks,
        "seed": seed,
        "utc_date": mp_runtime::calendar::format_utc_date(app.utc_date()),
        "state_hash": final_snap.state_hash,
        "stuck_window": stuck_window,
        "stuck_threshold_px": stuck_threshold_px,
        "progress": app.playtest_progress(),
        "score": app.playtest_metric(),
        "tracked_entity": tracked_json(report_data.tracked.as_ref(), final_snap.tick),
        "out": out,
        "width": width,
        "height": height,
    });
    if let Some(counts) = restore_counts {
        value["restored_entities"] = json!(counts.restored_entities);
        value["skipped_entities"] = json!(counts.skipped_entities);
        value["skipped_components"] = json!(counts.skipped_components);
    }
    if failed {
        value["exit_code"] = json!(EXIT_DIVERGENCE);
        value["error"] = json!(format!("playtest ended with outcome `{outcome}`: {reason}"));
    }
    if args.flag("--json") {
        print_json_capped(&value, args.flag("--verbose"));
    } else {
        println!(
            "playtest {outcome}: tick={}/{} hash={} out={out}",
            final_snap.tick, ticks, final_snap.state_hash
        );
    }
    if failed {
        Err(
            RunnerError::divergence(format!("playtest {outcome}: {reason}"))
                .reported_if(args.flag("--json")),
        )
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playtest_resolves_manifest_main_scene_and_rejects_non_finite_from_snapshot() {
        let dir = std::env::temp_dir().join(format!("mp-runner-playtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let game_scene = dir.join("scenes/game.scene.json");
        std::fs::write(
            &game_scene,
            r#"{"version":1,"name":"pt","canvas":{"width":32,"height":32},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[8,8]}}}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("mindpalace.toml"),
            "[project]\nname = \"pt\"\nmain_scene = \"scenes/game.scene.json\"\n",
        )
        .unwrap();
        let args = Args::parse("playtest", &["--path".into(), dir.display().to_string()]).unwrap();
        assert_eq!(crate::host::scene_path(&args).unwrap(), game_scene);
        let snap = dir.join("bad_from.json");
        std::fs::write(
            &snap,
            r#"{"entities":[{"id":1,"components":{"Transform":{"x":1e40}}}]}"#,
        )
        .unwrap();
        #[derive(Default)]
        struct Empty;
        impl GamePlugin for Empty {
            fn register(&self, _: &mut mp_runtime::GameApp) {}
        }
        let pt_args = Args::parse(
            "playtest",
            &[
                "--path".into(),
                dir.display().to_string(),
                "--from".into(),
                snap.display().to_string(),
                "--ticks".into(),
                "1".into(),
            ],
        )
        .unwrap();
        let err = run_playtest::<Empty>(&pt_args).unwrap_err();
        assert!(format!("{err:?}").contains("non-finite"), "{err:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
