//! `mp playtest`: deterministic playtest oracle (`won | lost | stuck | running`).

use std::path::Path;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::GameApp;
use mp_runtime::ui::{UiTree, render_headless_ui, ui_style_for};
use serde_json::json;

use crate::{
    CliError, EXIT_DIVERGENCE, EXIT_VALIDATION, absolute_path, diagnostic, manifest,
    print_json_with, project, run_compiled, sim_date, upload_headless_assets,
};

mod bounds;
mod oracle;
mod snapshot;

use oracle::{consumed_input_json, step_oracle, tracked_json};

pub(crate) struct PlaytestOptions<'a> {
    pub path: &'a Path,
    pub input: Option<&'a Path>,
    pub ticks: u64,
    pub seed: Option<u64>,
    pub stuck_window: u64,
    pub entity: Option<&'a str>,
    pub from: Option<&'a str>,
    pub date: Option<&'a str>,
    pub out: &'a Path,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub json: bool,
    pub non_spatial: bool,
    pub verbose: bool,
}

pub(crate) fn run(opts: PlaytestOptions<'_>) -> Result<u8, CliError> {
    if opts.ticks > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--ticks {} exceeds maximum of {} ticks",
            opts.ticks,
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    if opts.stuck_window == 0 {
        return Err(CliError::validation("--stuck-window must be >= 1"));
    }
    if opts.width.is_some_and(|w| !(1..=16_384).contains(&w))
        || opts.height.is_some_and(|h| !(1..=16_384).contains(&h))
    {
        return Err(CliError::validation(
            "--width/--height must be in 1..=16384",
        ));
    }
    let settings = manifest::Manifest::for_input(opts.path)?;
    let script = opts.input.map(diagnostic::read_input_script).transpose()?;
    let stuck_window = script
        .as_ref()
        .and_then(|s| s.stuck_window)
        .unwrap_or(opts.stuck_window);
    let stuck_threshold_px = script
        .as_ref()
        .and_then(|s| s.stuck_threshold_px)
        .unwrap_or(oracle::DEFAULT_THRESHOLD_PX);
    if stuck_window == 0 {
        return Err(CliError::validation("--stuck-window must be >= 1"));
    }
    let seed = mp_tools::launch_defaults::effective_seed(
        opts.seed.or_else(|| script.as_ref().and_then(|s| s.seed)),
        settings.sim.as_ref(),
    );
    let date = sim_date(
        opts.date,
        script.as_ref().and_then(|s| s.date.as_deref()),
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    if let Some((root, package)) = project::compiled_runner(opts.path) {
        return run_compiled(
            &root,
            &package,
            "playtest",
            forward_args(&opts, seed, date)?,
        );
    }
    let scene_path = project::resolve_scene(opts.path)?;
    let scene = project::load_scene(&scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let (width, height) = (
        opts.width.unwrap_or(canvas.0),
        opts.height.unwrap_or(canvas.1),
    );
    let mut app = GameApp::from_scene_with_source(
        scene,
        seed,
        Arc::new(FsAssetSource::new(mp_platform::assets::project_root(
            &scene_path,
        ))),
        scene_path.clone(),
    )
    .map_err(|e| CliError::validation(e.to_string()))?;
    app.set_utc_date_override(Some(date));
    oracle::apply_from(&mut app, opts.from)?;

    let report_data = step_oracle(
        &mut app,
        script,
        opts.ticks,
        stuck_window,
        stuck_threshold_px,
        opts.entity,
        opts.non_spatial,
    );
    let final_snap = app.snapshot();
    let non_bg = render_png(
        &mut app,
        canvas,
        (width, height),
        report_data.ui_probe,
        opts.out,
    )?;
    if non_bg == 0 {
        let msg =
            format!("rendered playtest frame is blank ({width}x{height}, 0 non-background px)");
        if opts.json {
            print_json_with(
                &json!({
                    "ok": false,
                    "command": "playtest",
                    "exit_code": EXIT_VALIDATION,
                    "scene": scene_path.display().to_string(),
                    "out": opts.out.display().to_string(),
                    "error": msg,
                }),
                opts.verbose,
            );
        }
        return Err(CliError::validation(msg).reported_if(opts.json));
    }

    let outcome = report_data.outcome;
    let stuck_kind = report_data.stuck_kind;
    let reason = report_data.reason;
    let failed = matches!(outcome, "lost" | "stuck");
    let mut report = json!({
        "ok": !failed,
        "command": "playtest",
        "scene": scene_path.display().to_string(),
        "outcome": outcome,
        "stuck_kind": stuck_kind,
        "reason": reason,
        "stagnation_reason": report_data.stagnation_reason,
        "last_consumed_input": consumed_input_json(report_data.last_consumed_input.as_ref()),
        "tick": final_snap.tick,
        "max_ticks": opts.ticks,
        "seed": seed,
        "utc_date": mp_runtime::calendar::format_utc_date(app.utc_date()),
        "state_hash": final_snap.state_hash,
        "stuck_window": stuck_window,
        "stuck_threshold_px": stuck_threshold_px,
        "progress": app.playtest_progress(),
        "score": app.playtest_metric(),
        "tracked_entity": tracked_json(report_data.tracked.as_ref(), final_snap.tick),
        "out": opts.out.display().to_string(),
        "width": width,
        "height": height,
    });
    if failed {
        report["exit_code"] = json!(EXIT_DIVERGENCE);
        report["error"] = json!(format!("playtest ended with outcome `{outcome}`: {reason}"));
    }
    if opts.json {
        print_json_with(&report, opts.verbose);
    } else {
        println!(
            "playtest {outcome}: tick={}/{} hash={} out={}",
            final_snap.tick,
            opts.ticks,
            final_snap.state_hash,
            opts.out.display()
        );
    }
    Ok(if failed { EXIT_DIVERGENCE } else { 0 })
}

fn forward_args(
    opts: &PlaytestOptions<'_>,
    seed: u64,
    date: mp_runtime::calendar::UtcDate,
) -> Result<Vec<String>, CliError> {
    let mut args = vec![
        "--ticks".to_owned(),
        opts.ticks.to_string(),
        "--seed".to_owned(),
        seed.to_string(),
        "--stuck-window".to_owned(),
        opts.stuck_window.to_string(),
        "--date".to_owned(),
        mp_runtime::calendar::format_utc_date(date),
        "--out".to_owned(),
        absolute_path(opts.out)?.display().to_string(),
        if opts.path.is_file() {
            "--scene"
        } else {
            "--path"
        }
        .to_owned(),
        absolute_path(opts.path)?.display().to_string(),
    ];
    if let Some(input) = opts.input {
        args.extend([
            "--input".to_owned(),
            absolute_path(input)?.display().to_string(),
        ]);
    }
    if let Some(entity) = opts.entity {
        args.extend(["--entity".to_owned(), entity.to_owned()]);
    }
    if let Some(from) = opts.from {
        let forwarded_from = if from.parse::<u64>().is_ok() {
            from.to_owned()
        } else {
            absolute_path(Path::new(from))?.display().to_string()
        };
        args.extend(["--from".to_owned(), forwarded_from]);
    }
    if let Some(w) = opts.width {
        args.extend(["--width".to_owned(), w.to_string()]);
    }
    if let Some(h) = opts.height {
        args.extend(["--height".to_owned(), h.to_string()]);
    }
    if opts.non_spatial {
        args.push("--non-spatial".to_owned());
    }
    if opts.json {
        args.push("--json".to_owned());
    }
    if opts.verbose {
        args.push("--verbose".to_owned());
    }
    Ok(args)
}

fn render_png(
    app: &mut GameApp,
    canvas: (u32, u32),
    (width, height): (u32, u32),
    mut ui_tree: Option<UiTree>,
    out: &Path,
) -> Result<u64, CliError> {
    let mut renderer =
        HeadlessRenderer::new(width, height).map_err(|e| CliError::toolchain(e.to_string()))?;
    let _textures = upload_headless_assets(app, &mut renderer)?;
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas.0 as f32 / canvas.1 as f32,
    ));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        canvas,
        app.camera_view(),
        viewport,
    );
    if app.scene().ui.is_some() {
        app.present_headless_ui(&mut ui_tree);
    }
    if let Some(tree) = ui_tree.as_ref() {
        let (theme, font) = ui_style_for(app);
        render_headless_ui(
            &mut renderer,
            tree,
            &theme,
            font,
            canvas,
            app.camera_view(),
            viewport,
            app.safe_area(),
        );
    }
    let rgba = renderer
        .read_rgba()
        .map_err(|e| CliError::toolchain(e.to_string()))?;
    let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", out.display())))?;
    Ok(stats.non_background)
}
