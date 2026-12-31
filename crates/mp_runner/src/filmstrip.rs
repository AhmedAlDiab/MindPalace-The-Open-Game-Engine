//! Compiled-host `snap --filmstrip`: multi-tick contact-sheet PNG through the
//! shared 2D+3D `RenderStage` composition path.

use std::path::{Path, PathBuf};

use mp_render_2d::HeadlessRenderer;
use mp_runtime::GamePlugin;
use serde_json::json;

use crate::host::render::{LayerMode, new_stage, render_frame};
use crate::host::{
    Args, RunnerError, SIM_DEFAULT_DATE, load_app_with_plugin, load_scene, read_input_script,
};

const MAX_FRAMES: usize = 32;
const DEFAULT_COUNT: usize = 8;
const DEFAULT_STEP: u64 = 6;
const MAX_COLS: usize = 4;
const LABEL_H: u32 = 16;
const MAX_SHEET_BYTES: usize = 64 * 1024 * 1024;

fn parse_ticks(args: &Args) -> Result<Vec<u64>, RunnerError> {
    if let Some(raw) = args.value("--ticks") {
        let mut out = Vec::new();
        for part in raw.split(',') {
            let trimmed = part.trim();
            let t = trimmed.parse::<u64>().map_err(|_| {
                RunnerError::validation(format!("invalid tick `{trimmed}` in --ticks"))
            })?;
            if t > mp_runtime::MAX_SIM_TICKS {
                return Err(RunnerError::validation(format!(
                    "tick {t} exceeds MAX_SIM_TICKS ({})",
                    mp_runtime::MAX_SIM_TICKS
                )));
            }
            out.push(t);
        }
        if out.is_empty() || out.len() > MAX_FRAMES {
            return Err(RunnerError::validation(format!(
                "--ticks must contain 1..={MAX_FRAMES} entries"
            )));
        }
        return Ok(out);
    }
    let count: usize = args.number("--count", DEFAULT_COUNT)?;
    let step: u64 = args.number("--step", DEFAULT_STEP)?;
    if count == 0 || count > MAX_FRAMES {
        return Err(RunnerError::validation(format!(
            "--count must be in 1..={MAX_FRAMES}"
        )));
    }
    if step == 0 {
        return Err(RunnerError::validation("--step must be >= 1"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t = (i as u64).saturating_mul(step);
        if t > mp_runtime::MAX_SIM_TICKS {
            return Err(RunnerError::validation(format!(
                "filmstrip tick {t} exceeds MAX_SIM_TICKS ({})",
                mp_runtime::MAX_SIM_TICKS
            )));
        }
        out.push(t);
    }
    Ok(out)
}

pub(crate) fn run_filmstrip<G: GamePlugin + Default>(args: &Args) -> Result<(), RunnerError> {
    let ticks = parse_ticks(args)?;
    let scene_path = args
        .value("--scene")
        .map(PathBuf::from)
        .or_else(|| args.positional.as_deref().map(PathBuf::from))
        .ok_or_else(|| RunnerError::validation("snap --filmstrip requires --scene FILE"))?;
    let scene = load_scene(&scene_path)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&scene_path)
        .map_err(RunnerError::validation)?;
    let script = args.value("--input").map(read_input_script).transpose()?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|s| s.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let date = match args
        .value("--date")
        .or_else(|| script.as_ref().and_then(|s| s.date.as_deref()))
        .or_else(|| {
            defaults
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref())
        }) {
        Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            RunnerError::validation(format!(
                "invalid --date {text}: expected YYYY-MM-DD (for example 2026-01-01)"
            ))
        })?,
        None => SIM_DEFAULT_DATE,
    };
    let (canvas_w, canvas_h) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let cell_w = args.number("--width", canvas_w.min(270))?.max(16);
    let cell_h = args.number("--height", canvas_h.min(480))?.max(16);
    if cell_w > 4_096 || cell_h > 4_096 {
        return Err(RunnerError::validation(
            "filmstrip cell dimensions must be <= 4096",
        ));
    }

    let cols = ticks.len().min(MAX_COLS) as u32;
    let rows = ticks.len().div_ceil(MAX_COLS) as u32;
    let full_cell_h = cell_h
        .checked_add(LABEL_H)
        .ok_or_else(|| RunnerError::validation("filmstrip cell height overflow"))?;
    let sheet_w = cols
        .checked_mul(cell_w)
        .ok_or_else(|| RunnerError::validation("filmstrip sheet width overflow"))?;
    let sheet_h = rows
        .checked_mul(full_cell_h)
        .ok_or_else(|| RunnerError::validation("filmstrip sheet height overflow"))?;
    let sheet_bytes = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| RunnerError::validation("filmstrip sheet size overflow"))?;
    if sheet_bytes > MAX_SHEET_BYTES {
        return Err(RunnerError::validation(format!(
            "filmstrip contact sheet ({sheet_bytes} B) exceeds limit ({MAX_SHEET_BYTES} B); reduce --count, --width, or --height"
        )));
    }

    let plugin = G::default();
    let mut renderer =
        HeadlessRenderer::new(cell_w, cell_h).map_err(|e| RunnerError::toolchain(e.to_string()))?;
    let mut stage = new_stage(&plugin, &mut renderer);
    let mut sheet = vec![0u8; sheet_bytes];
    for px in sheet.as_chunks_mut::<4>().0 {
        *px = [18, 20, 28, 255];
    }

    let mut frame_reports = Vec::with_capacity(ticks.len());
    let mut prev_hash: Option<String> = None;
    for (idx, &tick) in ticks.iter().enumerate() {
        let mut app = load_app_with_plugin(scene_path.clone(), scene.clone(), seed, &plugin)?;
        app.set_utc_date_override(Some(date));
        if tick == 0 {
            app.prepare_initial_frame();
        } else {
            mp_runtime::replay::run_replay(&mut app, script.clone(), tick);
        }
        let (rgba, _) = render_frame(
            &mut app,
            args,
            &mut renderer,
            &mut stage,
            (cell_w, cell_h),
            LayerMode::All,
            |app| {
                let mut ui = None;
                app.present_headless_ui(&mut ui);
                ui
            },
        )?;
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
        frame_reports.push(json!({ "tick": tick, "state_hash": state_hash, "changed": changed }));
    }

    let out = Path::new(args.value("--out").unwrap_or("filmstrip.png"));
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            RunnerError::asset(format!("could not create {}: {e}", parent.display()))
        })?;
    }
    mp_tools::write_png(out, sheet_w, sheet_h, &sheet)
        .map_err(|e| RunnerError::asset(format!("could not write {}: {e}", out.display())))?;
    if args.flag("--json") {
        println!(
            "{}",
            json!({
                "ok": true, "command": "snap", "mode": "filmstrip",
                "out": out.display().to_string(), "width": sheet_w, "height": sheet_h,
                "columns": cols, "rows": rows, "cell_width": cell_w, "cell_height": cell_h,
                "frames": frame_reports,
            })
        );
    } else {
        println!(
            "wrote filmstrip {} ({} frames, {}x{})",
            out.display(),
            frame_reports.len(),
            sheet_w,
            sheet_h
        );
    }
    Ok(())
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

#[cfg(test)]
#[path = "filmstrip_tests.rs"]
mod tests;
