//! `mp snap --filmstrip`: multi-tick labelled contact-sheet PNG generator.

use std::path::Path;
use std::sync::Arc;

use mp_render_2d::HeadlessRenderer;
use serde_json::json;

use crate::{CliError, FsAssetSource, manifest, project, sim_date};

const MAX_FRAMES: usize = 32;
const DEFAULT_COUNT: usize = 8;
const DEFAULT_STEP: u64 = 6;
const MAX_COLS: usize = 4;
const LABEL_H: u32 = 16;

/// Parameters for `mp snap --filmstrip`.
pub(crate) struct FilmstripOptions<'a> {
    pub(crate) scene_path: &'a Path,
    pub(crate) seed: Option<u64>,
    pub(crate) date: Option<&'a str>,
    pub(crate) out: &'a Path,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) count: Option<usize>,
    pub(crate) step: Option<u64>,
    pub(crate) ticks: Option<&'a str>,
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
    let ticks = parse_tick_list(&opts)?;
    let scene_file = project::resolve_scene(opts.scene_path)?;
    let settings = manifest::Manifest::for_input(&scene_file)?;
    let seed = opts
        .seed
        .unwrap_or_else(|| mp_tools::launch_defaults::effective_seed(None, settings.sim.as_ref()));
    let date = sim_date(
        opts.date,
        None,
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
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
    let mut renderer =
        HeadlessRenderer::new(cell_w, cell_h).map_err(|e| CliError::toolchain(e.to_string()))?;

    let cols = ticks.len().min(MAX_COLS) as u32;
    let rows = ticks.len().div_ceil(MAX_COLS) as u32;
    let full_cell_h = cell_h + LABEL_H;
    let sheet_w = cols * cell_w;
    let sheet_h = rows * full_cell_h;
    let mut sheet = vec![0u8; (sheet_w as usize) * (sheet_h as usize) * 4];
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
            app.run_ticks(tick);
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
        let rgba = renderer
            .read_rgba()
            .map_err(|e| CliError::toolchain(e.to_string()))?;
        let state_hash = app.snapshot().state_hash;
        let changed = prev_hash.as_deref().is_some_and(|p| p != state_hash);
        prev_hash = Some(state_hash.clone());

        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x = col * cell_w;
        let dst_y = row * full_cell_h;
        blit_cell(&mut sheet, sheet_w, &rgba, cell_w, cell_h, dst_x, dst_y);
        let short_hash: String = state_hash.chars().take(6).collect();
        let marker = if changed { "*" } else { " " };
        let label = format!("t{tick} {short_hash}{marker}");
        draw_text(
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
        crate::print_json(&json!({
            "ok": true,
            "command": "snap",
            "mode": "filmstrip",
            "out": opts.out.display().to_string(),
            "width": sheet_w,
            "height": sheet_h,
            "columns": cols,
            "rows": rows,
            "cell_width": cell_w,
            "cell_height": cell_h,
            "frames": frame_reports,
        }));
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

fn blit_cell(dst: &mut [u8], dst_w: u32, src: &[u8], w: u32, h: u32, ox: u32, oy: u32) {
    let row_bytes = (w as usize) * 4;
    for y in 0..h {
        let src_start = (y as usize) * row_bytes;
        let dst_start = (((oy + y) * dst_w + ox) as usize) * 4;
        dst[dst_start..dst_start + row_bytes]
            .copy_from_slice(&src[src_start..src_start + row_bytes]);
    }
}

fn draw_text(
    dst: &mut [u8],
    sheet_w: u32,
    sheet_h: u32,
    mut x: u32,
    y: u32,
    text: &str,
    color: [u8; 4],
) {
    for ch in text.chars() {
        let glyph = glyph_5x7(ch);
        for (ry, row) in glyph.iter().enumerate() {
            for rx in 0..5u32 {
                if (row >> (4 - rx)) & 1 == 1 {
                    let px = x + rx;
                    let py = y + ry as u32;
                    if px < sheet_w && py < sheet_h {
                        let off = ((py * sheet_w + px) as usize) * 4;
                        dst[off..off + 4].copy_from_slice(&color);
                    }
                }
            }
        }
        x = x.saturating_add(6);
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_lowercase() {
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        'a' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'b' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'c' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'd' => [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
        'e' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'f' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        't' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '*' => [0x00, 0x04, 0x15, 0x0e, 0x15, 0x04, 0x00],
        _ => [0; 7],
    }
}
