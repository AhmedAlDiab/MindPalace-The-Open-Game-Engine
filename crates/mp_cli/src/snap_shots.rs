//! Batch store screenshot runner for `mp snap --shots <spec.json>`.

use std::path::Path;
use std::sync::Arc;

use mp_render_2d::HeadlessRenderer;
use mp_tools::shots::{ResolvedShot, load_shots_spec};
use serde_json::json;

use crate::{
    CliError, EXIT_VALIDATION, FsAssetSource, absolute_path, diagnostic, fit_viewport, manifest,
    print_json, print_json_verbose, project, run_compiled_no_build_with_profile,
    run_compiled_with_options, sim_date, upload_headless_assets,
};

fn project_root_for_spec(
    spec_path: &Path,
    scene_hint: Option<&Path>,
) -> Result<std::path::PathBuf, CliError> {
    if let Some(hint) = scene_hint {
        let dir = if hint.is_dir() {
            hint.to_path_buf()
        } else {
            mp_platform::assets::project_root(hint)
        };
        return absolute_path(&dir);
    }
    let abs = absolute_path(spec_path)?;
    let mut cursor = abs.parent();
    while let Some(dir) = cursor {
        if dir.join("mindpalace.toml").is_file() || dir.join("Cargo.toml").is_file() {
            return Ok(dir.to_path_buf());
        }
        cursor = dir.parent();
    }
    Ok(abs
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from(".")))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_shots(
    spec_path: &Path,
    scene_hint: Option<&Path>,
    cli_seed: Option<u64>,
    cli_date: Option<&str>,
    no_build: bool,
    profile: Option<&str>,
    no_audio: bool,
    verbose: bool,
    json_output: bool,
) -> Result<u8, CliError> {
    let abs_spec = absolute_path(spec_path)?;
    let root = project_root_for_spec(&abs_spec, scene_hint)?;
    let mut shots = load_shots_spec(&abs_spec, &root).map_err(CliError::validation)?;
    for shot in &mut shots {
        if shot.scene.is_dir() {
            shot.scene = project::resolve_scene(&shot.scene)?;
        }
    }

    let first_scene = &shots[0].scene;
    if let Some((compiled_root, package)) = project::compiled_runner(first_scene) {
        let mut args = vec!["--shots".to_owned(), abs_spec.display().to_string()];
        if scene_hint.is_some() {
            args.extend(["--scene".to_owned(), root.display().to_string()]);
        }
        if let Some(seed) = cli_seed {
            args.extend(["--seed".to_owned(), seed.to_string()]);
        }
        if let Some(date) = cli_date {
            args.extend(["--date".to_owned(), date.to_owned()]);
        }
        if json_output {
            args.push("--json".to_owned());
        }
        if verbose {
            args.push("--verbose".to_owned());
        }
        if no_build {
            return run_compiled_no_build_with_profile(
                &compiled_root,
                &package,
                "snap",
                args,
                profile,
            );
        }
        return run_compiled_with_options(
            &compiled_root,
            &package,
            "snap",
            args,
            profile,
            no_audio,
        );
    }

    let mut renderer: Option<(u32, u32, HeadlessRenderer)> = None;
    let mut entries = Vec::with_capacity(shots.len());
    let mut any_blank = false;

    for shot in &shots {
        let settings = manifest::Manifest::for_input(&shot.scene)?;
        let seed = cli_seed.or(shot.seed).unwrap_or_else(|| {
            mp_tools::launch_defaults::effective_seed(None, settings.sim.as_ref())
        });
        let script = match shot.input.as_deref() {
            Some(p) => Some(diagnostic::read_input_script(p)?),
            None => None,
        };
        let date = sim_date(
            cli_date.or(shot.date.as_deref()),
            script.as_ref().and_then(|s| s.date.as_deref()),
            settings
                .sim
                .as_ref()
                .and_then(|s| s.default_date.as_deref()),
        )?;

        let scene = project::load_scene(&shot.scene)?;
        let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
            mp_platform::assets::project_root(&shot.scene),
        ));
        let mut app =
            mp_runtime::GameApp::from_scene_with_source(scene, seed, source, shot.scene.clone())
                .map_err(|e| CliError::validation(e.to_string()))?;
        app.set_utc_date_override(Some(date));
        if let Some(insets) = shot.safe_area {
            app.set_safe_area(mp_platform::SafeAreaInsets {
                left: insets[0].round().max(0.0) as u32,
                top: insets[1].round().max(0.0) as u32,
                right: insets[2].round().max(0.0) as u32,
                bottom: insets[3].round().max(0.0) as u32,
            });
        }
        let ui = mp_runtime::replay::run_replay_with_ui(&mut app, script, shot.tick);
        let (canvas_w, canvas_h) = app.canvas_size();
        let shot_w = shot.width.unwrap_or(canvas_w);
        let shot_h = shot.height.unwrap_or(canvas_h);

        let needs_new = !matches!(renderer, Some((w, h, _)) if w == shot_w && h == shot_h);
        if needs_new {
            let created = HeadlessRenderer::new(shot_w, shot_h)
                .map_err(|e| CliError::toolchain(e.to_string()))?;
            renderer = Some((shot_w, shot_h, created));
        }
        let (_, _, r) = renderer.as_mut().expect("renderer initialized");
        let _textures = upload_headless_assets(&app, r)?;
        let viewport = Some(fit_viewport(
            shot_w,
            shot_h,
            canvas_w as f32 / canvas_h as f32,
        ));
        r.render(
            app.clear_color(),
            &app.quads(),
            (canvas_w, canvas_h),
            app.camera_view(),
            viewport,
        );
        let mut ui_diag = None;
        if !shot.hide_ui
            && let Some(tree) = ui
        {
            let (theme, font) = mp_runtime::ui::ui_style_for(&app);
            let mut diagnostics = mp_runtime::ui::ui_diagnostics_for(
                &tree,
                &theme,
                font,
                [canvas_w as f32, canvas_h as f32],
            );
            diagnostics.dropped_gesture_count = app.dropped_gesture_count();
            diagnostics.dropped_buffered_touches = app.dropped_buffered_touches();
            diagnostics.dropped_stroke_events = app.dropped_stroke_events();
            diagnostics.dropped_colliders = app.dropped_colliders();
            diagnostics.dropped_tweens = app.dropped_tweens();
            diagnostics.dropped_timelines = app.dropped_timelines();
            diagnostics.dropped_anim_events = app.dropped_anim_events();
            ui_diag = Some(diagnostics);
            mp_runtime::ui::render_headless_ui(
                r,
                &tree,
                &theme,
                font,
                (canvas_w, canvas_h),
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
        }
        let rgba = r
            .read_rgba()
            .map_err(|e| CliError::toolchain(e.to_string()))?;
        let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
        let snapshot = app.snapshot();
        mp_tools::write_png(&shot.out_path, shot_w, shot_h, &rgba).map_err(|e| {
            CliError::asset(format!("could not write {}: {e}", shot.out_path.display()))
        })?;
        let blank = stats.non_background == 0;
        if blank {
            any_blank = true;
        }
        entries.push(entry_json(
            shot,
            shot_w,
            shot_h,
            &snapshot.state_hash,
            stats,
            blank,
            ui_diag.as_ref(),
            verbose,
        ));
    }

    let ok = !any_blank;
    if json_output {
        let mut envelope = json!({
            "ok": ok,
            "spec": abs_spec.display().to_string(),
            "count": entries.len(),
            "shots": entries,
        });
        if !ok {
            envelope["exit_code"] = json!(EXIT_VALIDATION);
            envelope["error"] = json!("one or more shots rendered blank");
        }
        if verbose {
            print_json_verbose(&envelope);
        } else {
            print_json(&envelope);
        }
        return Ok(if ok { 0 } else { EXIT_VALIDATION });
    }
    for entry in &entries {
        println!(
            "wrote {} ({}x{}, {} shaped px{})",
            entry["out"].as_str().unwrap_or(""),
            entry["width"],
            entry["height"],
            entry["non_background_pixels"],
            if entry["blank"].as_bool() == Some(true) {
                ", BLANK"
            } else {
                ""
            }
        );
    }
    if any_blank {
        return Err(CliError::validation("one or more shots rendered blank"));
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
fn entry_json(
    shot: &ResolvedShot,
    width: u32,
    height: u32,
    state_hash: &str,
    stats: mp_tools::PixelStats,
    blank: bool,
    ui_diag: Option<&mp_runtime::ui::UiDiagnostics>,
    verbose: bool,
) -> serde_json::Value {
    let mut value = json!({
        "name": shot.name,
        "scene": shot.scene.display().to_string(),
        "out": shot.out_path.display().to_string(),
        "width": width,
        "height": height,
        "tick": shot.tick,
        "hide_ui": shot.hide_ui,
        "non_background_pixels": stats.non_background,
        "distinct_colours": stats.distinct_colours,
        "blank": blank,
        "state_hash": state_hash,
    });
    if let Some(diag) = ui_diag {
        value["ui"] = if verbose {
            serde_json::to_value(diag).expect("ui diagnostics serialise")
        } else {
            serde_json::to_value(diag.summary()).expect("ui summary serialises")
        };
    }
    value
}
