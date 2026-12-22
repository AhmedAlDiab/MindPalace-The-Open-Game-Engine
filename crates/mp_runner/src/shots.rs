//! Batch store screenshot runner for compiled games (`<runner> snap --shots`).

use std::path::{Path, PathBuf};

use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::GamePlugin;
use mp_runtime::replay::run_replay as run_sim_replay;
use mp_tools::shots::load_shots_spec;
use serde_json::json;

use crate::host::{
    Args, EXIT_VALIDATION, RunnerError, SIM_DEFAULT_DATE, create_output_parent,
    load_app_from_scene, load_scene, print_json, read_input_script, upload_assets,
};

fn project_root_for_spec(spec_path: &Path, scene_hint: Option<&Path>) -> PathBuf {
    if let Some(hint) = scene_hint {
        return if hint.is_dir() {
            hint.to_path_buf()
        } else {
            mp_platform::assets::project_root(hint)
        };
    }
    let abs = if spec_path.is_absolute() {
        spec_path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(spec_path)
    };
    let mut cursor = abs.parent();
    while let Some(dir) = cursor {
        if dir.join("mindpalace.toml").is_file() || dir.join("Cargo.toml").is_file() {
            return dir.to_path_buf();
        }
        cursor = dir.parent();
    }
    if let Ok(cwd) = std::env::current_dir()
        && cwd.join("mindpalace.toml").is_file()
    {
        return cwd;
    }
    abs.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(crate) fn run_shots<G: GamePlugin + Default>(
    args: &Args,
    spec_path: &Path,
) -> Result<(), RunnerError> {
    let root = project_root_for_spec(spec_path, args.value("--scene").map(Path::new));
    let shots = load_shots_spec(spec_path, &root).map_err(RunnerError::validation)?;
    let cli_seed = match args.value("--seed") {
        Some(v) => Some(
            v.parse::<u64>()
                .map_err(|_| RunnerError::validation(format!("invalid --seed `{v}`")))?,
        ),
        None => None,
    };
    let cli_date = args.value("--date");

    let mut renderer: Option<(u32, u32, HeadlessRenderer)> = None;
    let mut stage: Option<Box<dyn mp_runtime::RenderStage>> = None;
    let plugin = G::default();
    let mut entries = Vec::with_capacity(shots.len());
    let mut any_blank = false;

    for shot in &shots {
        let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&shot.scene)
            .map_err(RunnerError::validation)?;
        let seed = cli_seed.or(shot.seed).unwrap_or_else(|| {
            mp_tools::launch_defaults::effective_seed(None, defaults.sim.as_ref())
        });
        let script = shot
            .input
            .as_deref()
            .map(|p| read_input_script(&p.display().to_string()))
            .transpose()?;
        let date_str = cli_date
            .or(shot.date.as_deref())
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref()))
            .or_else(|| {
                defaults
                    .sim
                    .as_ref()
                    .and_then(|s| s.default_date.as_deref())
            });
        let date = match date_str {
            Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
                RunnerError::validation(format!("invalid date {text}: expected YYYY-MM-DD"))
            })?,
            None => SIM_DEFAULT_DATE,
        };

        let scene = load_scene(&shot.scene)?;
        let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
        let mut app = load_app_from_scene::<G>(shot.scene.clone(), scene, seed)?;
        app.set_utc_date_override(Some(date));
        if let Some(insets) = shot.safe_area {
            app.set_safe_area(mp_platform::SafeAreaInsets {
                left: insets[0].round().max(0.0) as u32,
                top: insets[1].round().max(0.0) as u32,
                right: insets[2].round().max(0.0) as u32,
                bottom: insets[3].round().max(0.0) as u32,
            });
        }
        run_sim_replay(&mut app, script, shot.tick);

        let needs_new = !matches!(renderer, Some((w, h, _)) if w == shot.width && h == shot.height);
        if needs_new {
            let created = HeadlessRenderer::new(shot.width, shot.height)
                .map_err(|e| RunnerError::toolchain(e.to_string()))?;
            stage = plugin.render_stage(
                created.gpu(),
                mp_runtime::render::wgpu::TextureFormat::Rgba8UnormSrgb,
            );
            renderer = Some((shot.width, shot.height, created));
        }
        let (_, _, r) = renderer.as_mut().expect("renderer initialized");
        let _textures = upload_assets(&app, r)?;
        let mut quads = Vec::with_capacity(4096);
        app.quads_into(&mut quads);
        let viewport = Some(fit_viewport(
            shot.width,
            shot.height,
            canvas.0 as f32 / canvas.1 as f32,
        ));
        if let Some(stage) = stage.as_mut() {
            r.gpu().take_depth_failed();
            stage.prepare(&app, shot.width, shot.height);
            let stage_clears = stage.clears_color();
            let camera = app.camera_view();
            let clear = app.clear_color();
            r.render_with_clear(
                (!stage_clears).then_some(clear),
                |gpu, enc, view, r2d, batch| {
                    let mut ctx = mp_runtime::render::FrameContext {
                        gpu,
                        clear_this_pass: stage_clears,
                        clear_color: clear,
                        device: &gpu.device,
                        queue: &gpu.queue,
                        encoder: enc,
                        view,
                        format: mp_runtime::render::wgpu::TextureFormat::Rgba8UnormSrgb,
                        width: shot.width,
                        height: shot.height,
                    };
                    stage.draw(&mut ctx);
                    batch.clear();
                    batch.extend(quads.iter().copied());
                    r2d.render(
                        &gpu.device,
                        &gpu.queue,
                        enc,
                        view,
                        canvas,
                        camera,
                        viewport,
                        batch,
                    );
                },
            );
            crate::host::check_frame_depth(r, args)?;
        } else {
            r.render(
                app.clear_color(),
                &quads,
                canvas,
                app.camera_view(),
                viewport,
            );
        }
        let mut ui_diag = None;
        if !shot.hide_ui
            && let Some((mut tree, theme, font)) = mp_runtime::ui::styled_ui_for(&app)
        {
            mp_runtime::ui::prepare_ui(&mut tree, &app, canvas);
            let mut diagnostics = mp_runtime::ui::ui_diagnostics_for(
                &tree,
                &theme,
                font,
                [canvas.0 as f32, canvas.1 as f32],
            );
            diagnostics.dropped_gesture_count = app.dropped_gesture_count();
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
                canvas,
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
        }
        let rgba = r
            .read_rgba()
            .map_err(|e| RunnerError::toolchain(e.to_string()))?;
        let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
        create_output_parent(&shot.out_path)?;
        mp_tools::write_png(&shot.out_path, shot.width, shot.height, &rgba).map_err(|e| {
            RunnerError::asset(format!("could not write {}: {e}", shot.out_path.display()))
        })?;
        let blank = stats.non_background == 0;
        if blank {
            any_blank = true;
        }
        let snapshot = app.snapshot();
        let mut entry = json!({
            "name": shot.name,
            "scene": shot.scene.display().to_string(),
            "out": shot.out_path.display().to_string(),
            "width": shot.width,
            "height": shot.height,
            "tick": shot.tick,
            "hide_ui": shot.hide_ui,
            "non_background_pixels": stats.non_background,
            "distinct_colours": stats.distinct_colours,
            "blank": blank,
            "state_hash": snapshot.state_hash,
        });
        if let Some(diag) = &ui_diag {
            entry["ui"] = if args.flag("--verbose") {
                serde_json::to_value(diag).expect("ui diagnostics serialise")
            } else {
                serde_json::to_value(diag.summary()).expect("ui summary serialises")
            };
        }
        entries.push(entry);
    }

    let ok = !any_blank;
    if args.flag("--json") {
        let mut envelope = json!({
            "ok": ok,
            "spec": spec_path.display().to_string(),
            "count": entries.len(),
            "shots": entries,
        });
        if !ok {
            envelope["exit_code"] = json!(EXIT_VALIDATION);
            envelope["error"] = json!("one or more shots rendered blank");
        }
        print_json(&envelope);
    }
    if any_blank {
        return Err(RunnerError::validation("one or more shots rendered blank"));
    }
    Ok(())
}
