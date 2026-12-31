//! Pure-Rust animated GIF89a capture for `mp snap --gif`.

mod encode;

use std::path::Path;
use std::sync::Arc;

use mp_render_2d::HeadlessRenderer;
use serde_json::json;

use crate::{CliError, FsAssetSource, manifest, project, sim_date, snap_overlay};

const MAX_FRAMES: usize = 32;
const DEFAULT_COUNT: usize = 8;
const DEFAULT_STEP: u64 = 6;
const DEFAULT_DELAY_MS: u32 = 100;
const MIN_DELAY_MS: u32 = 10;
const MAX_DELAY_MS: u32 = 10_000;

/// Parameters for `mp snap --gif`.
pub(crate) struct GifOptions<'a> {
    pub(crate) scene_path: &'a Path,
    pub(crate) input: Option<&'a Path>,
    pub(crate) seed: Option<u64>,
    pub(crate) date: Option<&'a str>,
    pub(crate) out: &'a Path,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) count: Option<usize>,
    pub(crate) step: Option<u64>,
    pub(crate) ticks: Option<&'a str>,
    pub(crate) delay_ms: Option<u32>,
    pub(crate) debug_overlay: Option<&'a str>,
    pub(crate) verbose: bool,
    pub(crate) json_output: bool,
}

fn parse_tick_list(opts: &GifOptions<'_>) -> Result<Vec<u64>, CliError> {
    if let Some(raw) = opts.ticks {
        let mut out = Vec::new();
        for part in raw.split(',') {
            let trimmed = part.trim();
            let t = trimmed.parse::<u64>().map_err(|_| {
                CliError::validation(format!("invalid tick `{trimmed}` in --ticks"))
            })?;
            if t > mp_runtime::MAX_SIM_TICKS {
                return Err(CliError::validation(format!(
                    "tick {t} exceeds MAX_SIM_TICKS ({})",
                    mp_runtime::MAX_SIM_TICKS
                )));
            }
            out.push(t);
        }
        if out.is_empty() || out.len() > MAX_FRAMES {
            return Err(CliError::validation(format!(
                "--ticks must contain 1..={MAX_FRAMES} entries"
            )));
        }
        return Ok(out);
    }
    let count = opts.count.unwrap_or(DEFAULT_COUNT);
    let step = opts.step.unwrap_or(DEFAULT_STEP);
    if count == 0 || count > MAX_FRAMES {
        return Err(CliError::validation(format!(
            "--count must be in 1..={MAX_FRAMES}"
        )));
    }
    if step == 0 {
        return Err(CliError::validation("--step must be >= 1"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t = (i as u64).saturating_mul(step);
        if t > mp_runtime::MAX_SIM_TICKS {
            return Err(CliError::validation(format!(
                "gif tick {t} exceeds MAX_SIM_TICKS ({})",
                mp_runtime::MAX_SIM_TICKS
            )));
        }
        out.push(t);
    }
    Ok(out)
}

pub(crate) fn run(opts: GifOptions<'_>) -> Result<u8, CliError> {
    let overlay_layers = opts
        .debug_overlay
        .map(snap_overlay::OverlayLayers::parse)
        .transpose()?;
    let delay_ms = opts.delay_ms.unwrap_or(DEFAULT_DELAY_MS);
    if !(MIN_DELAY_MS..=MAX_DELAY_MS).contains(&delay_ms) {
        return Err(CliError::validation(format!(
            "--delay-ms {delay_ms} must be in {MIN_DELAY_MS}..={MAX_DELAY_MS}"
        )));
    }
    let ticks = parse_tick_list(&opts)?;
    let scene_file = project::resolve_scene(opts.scene_path)?;
    let settings = manifest::Manifest::for_input(&scene_file)?;
    let script = opts
        .input
        .map(crate::diagnostic::read_input_script)
        .transpose()?;
    let seed = opts.seed.unwrap_or_else(|| {
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|s| s.seed),
            settings.sim.as_ref(),
        )
    });
    let date = sim_date(
        opts.date,
        script.as_ref().and_then(|s| s.date.as_deref()),
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    let scene = project::load_scene(&scene_file)?;
    let (canvas_w, canvas_h) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = opts.width.unwrap_or(canvas_w.min(270)).max(1);
    let height = opts.height.unwrap_or(canvas_h.min(480)).max(1);
    if width > 4_096 || height > 4_096 {
        return Err(CliError::validation(
            "gif dimensions must be in 1..=4096 pixels",
        ));
    }

    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(&scene_file),
    ));
    let mut renderer =
        HeadlessRenderer::new(width, height).map_err(|e| CliError::toolchain(e.to_string()))?;

    let palette = encode::build_palette();
    let mut gif_bytes = encode::encode_header(width as u16, height as u16, &palette);
    let delay_cs = ((delay_ms + 5) / 10).max(1) as u16;
    let mut frame_reports = Vec::with_capacity(ticks.len());

    for &tick in &ticks {
        let mut app = mp_runtime::GameApp::from_scene_with_source(
            scene.clone(),
            seed,
            source.clone(),
            scene_file.clone(),
        )
        .map_err(|e| CliError::validation(e.to_string()))?;
        app.set_utc_date_override(Some(date));
        if tick == 0 {
            app.prepare_initial_frame();
        } else {
            crate::diagnostic::run_replay(&mut app, script.clone(), tick);
        }
        let _textures = crate::upload_headless_assets(&app, &mut renderer)?;
        let viewport = Some(crate::fit_viewport(
            width,
            height,
            canvas_w as f32 / canvas_h as f32,
        ));
        renderer.render(
            app.clear_color(),
            &app.quads(),
            (canvas_w, canvas_h),
            app.camera_view(),
            viewport,
        );
        let mut ui = None;
        app.present_headless_ui(&mut ui);
        if let Some(tree) = ui.as_ref() {
            let (theme, font) = mp_runtime::ui::ui_style_for(&app);
            mp_runtime::ui::render_headless_ui(
                &mut renderer,
                tree,
                &theme,
                font,
                (canvas_w, canvas_h),
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
        }
        let mut rgba = renderer
            .read_rgba()
            .map_err(|e| CliError::toolchain(e.to_string()))?;
        if let Some(layers) = overlay_layers {
            snap_overlay::composite(
                &mut rgba,
                width,
                height,
                (canvas_w, canvas_h),
                viewport,
                &app,
                ui.as_ref(),
                layers,
            );
        }
        let state_hash = app.snapshot().state_hash;
        let indices = encode::quantize_frame(&rgba, &palette);
        encode::encode_frame(
            &mut gif_bytes,
            width as u16,
            height as u16,
            delay_cs,
            &indices,
        );
        frame_reports.push(json!({ "tick": tick, "state_hash": state_hash }));
    }
    gif_bytes.push(0x3B);

    if let Some(parent) = opts.out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    std::fs::write(opts.out, &gif_bytes)
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", opts.out.display())))?;

    if opts.json_output {
        let mut report = json!({
            "ok": true,
            "command": "snap",
            "mode": "gif",
            "path": opts.out.display().to_string(),
            "width": width,
            "height": height,
            "bytes": gif_bytes.len(),
            "delay_ms": delay_ms,
            "frames": frame_reports,
        });
        if let Some(layers) = overlay_layers {
            report["overlay_layers"] = json!(layers.names());
        }
        crate::print_json_with(&report, opts.verbose);
    } else {
        println!(
            "wrote gif {} ({} frames, {}x{}, {} B)",
            opts.out.display(),
            frame_reports.len(),
            width,
            height,
            gif_bytes.len()
        );
    }
    Ok(0)
}
