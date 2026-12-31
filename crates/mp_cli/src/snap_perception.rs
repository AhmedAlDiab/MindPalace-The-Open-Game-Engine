//! CLI wrapper for the 3-tier perception ladder (`--ascii`, `--dom`, `--crop`).

use std::path::Path;

use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::viewport::canvas_rect_to_physical;
use mp_tools::png_ops::crop_rgba;
use mp_tools::snap_perception::{
    ASCII_HEIGHT, ASCII_WIDTH, CropSpec, build_dom, parse_crop_spec, render_ascii,
};
use serde_json::json;

use crate::{CliError, print_json, print_json_verbose};

pub struct PerceptionOptions<'a> {
    pub scene_path: &'a Path,
    pub tick: u64,
    pub input: Option<&'a Path>,
    pub seed: Option<u64>,
    pub date: Option<&'a str>,
    pub out: Option<&'a Path>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub ascii: bool,
    pub dom: bool,
    pub crop: Option<&'a str>,
    pub no_build: bool,
    pub profile: Option<&'a str>,
    pub no_audio: bool,
    pub verbose: bool,
    pub json_output: bool,
}

/// Execute `--ascii`, `--dom`, and/or `--crop` (CPU-only when `--crop` and `--out` are absent).
pub fn run_perception(opts: PerceptionOptions<'_>) -> Result<u8, CliError> {
    let resolved;
    let scene_path = if opts.scene_path.is_dir() {
        resolved = crate::project::resolve_scene(opts.scene_path)?;
        resolved.as_path()
    } else {
        opts.scene_path
    };
    if let Some((root, package)) = crate::project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".to_owned(),
            crate::absolute_path(scene_path)?.display().to_string(),
            "--tick".to_owned(),
            opts.tick.to_string(),
        ];
        if let Some(input) = opts.input {
            args.extend([
                "--input".to_owned(),
                crate::absolute_path(input)?.display().to_string(),
            ]);
        }
        if let Some(seed) = opts.seed {
            args.extend(["--seed".to_owned(), seed.to_string()]);
        }
        if let Some(date) = opts.date {
            args.extend(["--date".to_owned(), date.to_owned()]);
        }
        if let Some(out) = opts.out {
            args.extend([
                "--out".to_owned(),
                crate::absolute_path(out)?.display().to_string(),
            ]);
        }
        if let Some(w) = opts.width {
            args.extend(["--width".to_owned(), w.to_string()]);
        }
        if let Some(h) = opts.height {
            args.extend(["--height".to_owned(), h.to_string()]);
        }
        if opts.ascii {
            args.push("--ascii".to_owned());
        }
        if opts.dom {
            args.push("--dom".to_owned());
        }
        if let Some(crop) = opts.crop {
            args.extend(["--crop".to_owned(), crop.to_owned()]);
        }
        if opts.json_output {
            args.push("--json".to_owned());
        }
        if opts.verbose {
            args.push("--verbose".to_owned());
        }
        if opts.no_build {
            return crate::run_compiled_no_build_with_profile(
                &root,
                &package,
                "snap",
                args,
                opts.profile,
            );
        }
        return crate::run_compiled_with_options(
            &root,
            &package,
            "snap",
            args,
            opts.profile,
            opts.no_audio,
        );
    }

    let mut app = crate::load_snap_app(scene_path, 0, opts.seed, opts.date)?;
    if let Some(input_path) = opts.input {
        let script = crate::diagnostic::read_input_script(input_path)?;
        let _ = mp_runtime::replay::run_replay_with_ui(&mut app, Some(script), opts.tick);
    } else if opts.tick > 0 {
        let _ = mp_runtime::replay::run_replay_with_ui(&mut app, None, opts.tick);
    }
    let canvas = (
        app.scene().canvas.width.max(1),
        app.scene().canvas.height.max(1),
    );
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    let boxes = crate::snap_query::collect_spatial_boxes(&app, canvas);

    let mut payload = json!({
        "ok": true,
        "scene": scene_path.display().to_string(),
        "tick": app.tick(),
        "canvas": [canvas.0, canvas.1],
    });
    if opts.ascii {
        let map = render_ascii(&boxes, canvas_f, ASCII_WIDTH, ASCII_HEIGHT);
        payload["ascii"] = serde_json::to_value(&map).expect("ascii map serializes");
    }
    if opts.dom {
        let dom = build_dom(&boxes);
        payload["dom"] = serde_json::to_value(&dom).expect("dom serializes");
    }

    if let Some(crop_raw) = opts.crop {
        let width = opts.width.unwrap_or(canvas.0);
        let height = opts.height.unwrap_or(canvas.1);
        if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
            return Err(CliError::validation(format!(
                "snapshot size {width}x{height} is outside 1..=16384"
            )));
        }
        let spec = parse_crop_spec(crop_raw).map_err(CliError::validation)?;
        let phys_rect = match spec {
            CropSpec::Rect(r) => [
                r[0].floor() as i32,
                r[1].floor() as i32,
                r[2].ceil() as i32,
                r[3].ceil() as i32,
            ],
            CropSpec::Target(name) => {
                let target = boxes
                    .iter()
                    .find(|b| b.name == name)
                    .ok_or_else(|| CliError::validation(format!("unknown crop target `{name}`")))?;
                canvas_rect_to_physical(target.rect, [width, height], canvas_f)
            }
        };
        if phys_rect[2] <= 0 || phys_rect[3] <= 0 {
            return Err(CliError::validation(format!(
                "crop rectangle {phys_rect:?} is empty"
            )));
        }
        let x0 = phys_rect[0].max(0);
        let y0 = phys_rect[1].max(0);
        let x1 = phys_rect[0].saturating_add(phys_rect[2]).min(width as i32);
        let y1 = phys_rect[1].saturating_add(phys_rect[3]).min(height as i32);
        if x1 <= x0 || y1 <= y0 {
            return Err(CliError::validation(format!(
                "crop rectangle {phys_rect:?} is outside {width}x{height}"
            )));
        }
        let out_path = opts.out.unwrap_or_else(|| Path::new("snap.png"));
        let mut renderer = HeadlessRenderer::new(width, height)
            .map_err(|error| CliError::toolchain(error.to_string()))?;
        let _textures = crate::upload_headless_assets(&app, &mut renderer)?;
        let viewport = Some(fit_viewport(width, height, canvas_f[0] / canvas_f[1]));
        renderer.render(
            app.clear_color(),
            &app.quads(),
            canvas,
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
                canvas,
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
        }
        let rgba = renderer
            .read_rgba()
            .map_err(|error| CliError::toolchain(error.to_string()))?;
        let (cw, ch, cropped) =
            crop_rgba(&rgba, width, height, phys_rect).map_err(CliError::validation)?;
        mp_tools::write_png(out_path, cw, ch, &cropped)
            .map_err(|e| CliError::asset(format!("could not write {}: {e}", out_path.display())))?;
        payload["out"] = json!(out_path.display().to_string());
        payload["width"] = json!(cw);
        payload["height"] = json!(ch);
        payload["crop_rect"] = json!(phys_rect);
        if opts.json_output {
            let stats = mp_tools::pixel_stats_within(&cropped, app.background_srgb8(), 1);
            payload["non_background_pixels"] = json!(stats.non_background);
            payload["blank"] = json!(stats.non_background == 0);
        }
    }

    if opts.json_output {
        if opts.verbose {
            print_json_verbose(&payload);
        } else {
            print_json(&payload);
        }
    } else {
        if opts.ascii
            && let Some(rows) = payload["ascii"]["rows"].as_array()
        {
            for r in rows {
                println!("{}", r.as_str().unwrap_or_default());
            }
        }
        if opts.dom
            && let Some(nodes) = payload["dom"].as_array()
        {
            for n in nodes {
                println!(
                    "{} {} {:?} visible={}",
                    n["id"], n["name"], n["rect"], n["visible"]
                );
            }
        }
        if opts.crop.is_some() {
            println!(
                "wrote {} ({}x{})",
                payload["out"].as_str().unwrap_or("snap.png"),
                payload["width"],
                payload["height"]
            );
        }
    }
    Ok(0)
}
