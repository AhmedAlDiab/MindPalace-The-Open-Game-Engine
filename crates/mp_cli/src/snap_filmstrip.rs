//! `mp snap --filmstrip`: multi-tick labelled contact-sheet PNG generator.

use mp_render_2d::HeadlessRenderer;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

use crate::{CliError, FsAssetSource, manifest, project, sim_date};

const MAX_FRAMES: usize = 32;
const DEFAULT_COUNT: usize = 8;
const DEFAULT_STEP: u64 = 6;
const MAX_COLS: usize = 4;
const LABEL_H: u32 = 16;
const MAX_SHEET_BYTES: usize = 64 * 1024 * 1024;

#[path = "snap_filmstrip_font.rs"]
mod font;

/// Parameters for `mp snap --filmstrip`.
pub(crate) struct FilmstripOptions<'a> {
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
    pub(crate) debug_overlay: Option<&'a str>,
    pub(crate) no_build: bool,
    pub(crate) verbose: bool,
    pub(crate) json_output: bool,
}

fn parse_tick_list(opts: &FilmstripOptions<'_>) -> Result<Vec<u64>, CliError> {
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
                "filmstrip tick {t} exceeds MAX_SIM_TICKS ({})",
                mp_runtime::MAX_SIM_TICKS
            )));
        }
        out.push(t);
    }
    Ok(out)
}

pub(crate) fn run(opts: FilmstripOptions<'_>) -> Result<u8, CliError> {
    let overlay_layers = opts
        .debug_overlay
        .map(crate::snap_overlay::OverlayLayers::parse)
        .transpose()?;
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
    if opts.debug_overlay.is_none()
        && let Some((root, package)) = project::compiled_runner(&scene_file)
    {
        let mut args = vec![
            "--filmstrip".to_owned(),
            "--scene".to_owned(),
            crate::absolute_path(&scene_file)?.display().to_string(),
            "--seed".to_owned(),
            seed.to_string(),
            "--date".to_owned(),
            format!("{:04}-{:02}-{:02}", date.0, date.1, date.2),
            "--out".to_owned(),
            crate::absolute_path(opts.out)?.display().to_string(),
        ];
        if let Some(input) = opts.input {
            args.extend([
                "--input".to_owned(),
                crate::absolute_path(input)?.display().to_string(),
            ]);
        }
        if let Some(w) = opts.width {
            args.extend(["--width".to_owned(), w.to_string()]);
        }
        if let Some(h) = opts.height {
            args.extend(["--height".to_owned(), h.to_string()]);
        }
        if let Some(c) = opts.count {
            args.extend(["--count".to_owned(), c.to_string()]);
        }
        if let Some(s) = opts.step {
            args.extend(["--step".to_owned(), s.to_string()]);
        }
        if let Some(t) = opts.ticks {
            args.extend(["--ticks".to_owned(), t.to_owned()]);
        }
        if opts.json_output {
            args.push("--json".to_owned());
        }
        if opts.verbose {
            args.push("--verbose".to_owned());
        }
        return if opts.no_build {
            crate::run_compiled_no_build(&root, &package, "snap", args)
        } else {
            crate::run_compiled(&root, &package, "snap", args)
        };
    }
    let scene = project::load_scene(&scene_file)?;
    let (canvas_w, canvas_h) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let cell_w = opts.width.unwrap_or(canvas_w.min(270)).max(16);
    let cell_h = opts.height.unwrap_or(canvas_h.min(480)).max(16);
    if cell_w > 4_096 || cell_h > 4_096 {
        return Err(CliError::validation(
            "filmstrip cell dimensions must be <= 4096",
        ));
    }

    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(&scene_file),
    ));
    let cols = ticks.len().min(MAX_COLS) as u32;
    let rows = ticks.len().div_ceil(MAX_COLS) as u32;
    let full_cell_h = cell_h
        .checked_add(LABEL_H)
        .ok_or_else(|| CliError::validation("filmstrip cell height overflow"))?;
    let sheet_w = cols
        .checked_mul(cell_w)
        .ok_or_else(|| CliError::validation("filmstrip sheet width overflow"))?;
    let sheet_h = rows
        .checked_mul(full_cell_h)
        .ok_or_else(|| CliError::validation("filmstrip sheet height overflow"))?;
    let sheet_bytes = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| CliError::validation("filmstrip sheet size overflow"))?;
    if sheet_bytes > MAX_SHEET_BYTES {
        return Err(CliError::validation(format!(
            "filmstrip contact sheet ({sheet_bytes} B) exceeds limit ({MAX_SHEET_BYTES} B); reduce --count, --width, or --height"
        )));
    }
    let mut renderer =
        HeadlessRenderer::new(cell_w, cell_h).map_err(|e| CliError::toolchain(e.to_string()))?;
    let mut sheet = vec![0u8; sheet_bytes];
    for px in sheet.as_chunks_mut::<4>().0 {
        *px = [18, 20, 28, 255];
    }

    let mut frame_reports = Vec::with_capacity(ticks.len());
    let mut prev_hash: Option<String> = None;

    for (idx, &tick) in ticks.iter().enumerate() {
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
            cell_w,
            cell_h,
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
            crate::snap_overlay::composite(
                &mut rgba,
                cell_w,
                cell_h,
                (canvas_w, canvas_h),
                viewport,
                &app,
                ui.as_ref(),
                layers,
            );
        }
        let state_hash = app.snapshot().state_hash;
        let changed = prev_hash.as_deref().is_some_and(|p| p != state_hash);
        prev_hash = Some(state_hash.clone());

        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x = col * cell_w;
        let dst_y = row * full_cell_h;
        font::blit_cell(&mut sheet, sheet_w, &rgba, cell_w, cell_h, dst_x, dst_y);
        let short_hash: String = state_hash.chars().take(6).collect();
        let marker = if changed { "*" } else { " " };
        let label = format!("t{tick} {short_hash}{marker}");
        font::draw_text(
            &mut sheet,
            sheet_w,
            sheet_h,
            dst_x + 4,
            dst_y + cell_h + 4,
            &label,
            [235, 240, 250, 255],
        );

        frame_reports.push(json!({
            "tick": tick,
            "state_hash": state_hash,
            "changed": changed,
        }));
    }

    if let Some(parent) = opts.out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    mp_tools::write_png(opts.out, sheet_w, sheet_h, &sheet)
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", opts.out.display())))?;

    if opts.json_output {
        let mut report = json!({
            "ok": true, "command": "snap", "mode": "filmstrip",
            "out": opts.out.display().to_string(), "width": sheet_w, "height": sheet_h,
            "columns": cols, "rows": rows, "cell_width": cell_w, "cell_height": cell_h,
            "frames": frame_reports,
        });
        if let Some(layers) = overlay_layers {
            report["overlay_layers"] = json!(layers.names());
        }
        crate::print_json_with(&report, opts.verbose);
    } else {
        println!(
            "wrote filmstrip {} ({} frames, {}x{})",
            opts.out.display(),
            frame_reports.len(),
            sheet_w,
            sheet_h
        );
    }
    Ok(0)
}
