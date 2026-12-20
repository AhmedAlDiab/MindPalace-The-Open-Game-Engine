//! Compiled-runner parity for `--ascii`, `--dom`, and `--crop`.

use std::path::Path;

use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::GamePlugin;
use mp_runtime::viewport::canvas_rect_to_physical;
use mp_tools::png_ops::crop_rgba;
use mp_tools::snap_perception::{
    ASCII_HEIGHT, ASCII_WIDTH, CropSpec, build_dom, parse_crop_spec, render_ascii,
};
use serde_json::json;

use crate::host::{
    Args, RunnerError, load_app, load_scene, print_json_capped, upload_assets, validate_ticks,
};

pub(crate) fn run_perception<G: GamePlugin + Default>(args: &Args) -> Result<(), RunnerError> {
    let scene_path = args
        .value("--scene")
        .map(Path::new)
        .or_else(|| args.positional.as_deref().map(Path::new))
        .ok_or_else(|| RunnerError::validation("snap requires --scene FILE"))?;
    let scene = load_scene(scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    let tick = validate_ticks("--tick", args.number("--tick", 0u64)?)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(scene_path)
        .map_err(RunnerError::validation)?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(None, defaults.sim.as_ref()),
    )?;
    let mut app = load_app::<G>(scene_path, seed)?;
    if let Some(text) = args.value("--date").or_else(|| {
        defaults
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref())
    }) {
        let date = mp_runtime::calendar::parse_utc_date(text)
            .ok_or_else(|| RunnerError::validation(format!("invalid --date value: {text}")))?;
        app.set_utc_date_override(Some(date));
    }
    app.run_ticks(tick);

    let boxes = crate::query::collect_spatial_boxes(&app, canvas);
    let mut payload = json!({
        "ok": true,
        "scene": scene_path.display().to_string(),
        "tick": app.tick(),
        "canvas": [canvas.0, canvas.1],
    });
    if args.flag("--ascii") {
        payload["ascii"] =
            serde_json::to_value(render_ascii(&boxes, canvas_f, ASCII_WIDTH, ASCII_HEIGHT))
                .expect("ascii map serializes");
    }
    if args.flag("--dom") {
        payload["dom"] = serde_json::to_value(build_dom(&boxes)).expect("dom serializes");
    }
    if let Some(crop_raw) = args.value("--crop") {
        let width = args.number("--width", canvas.0)?;
        let height = args.number("--height", canvas.1)?;
        if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
            return Err(RunnerError::validation(format!(
                "snapshot size {width}x{height} is outside 1..=16384"
            )));
        }
        let spec = parse_crop_spec(crop_raw).map_err(RunnerError::validation)?;
        let phys_rect = match spec {
            CropSpec::Rect(r) => [
                r[0].floor() as i32,
                r[1].floor() as i32,
                r[2].ceil() as i32,
                r[3].ceil() as i32,
            ],
            CropSpec::Target(name) => {
                let target = boxes.iter().find(|b| b.name == name).ok_or_else(|| {
                    RunnerError::validation(format!("unknown crop target `{name}`"))
                })?;
                canvas_rect_to_physical(target.rect, [width, height], canvas_f)
            }
        };
        if phys_rect[2] <= 0 || phys_rect[3] <= 0 {
            return Err(RunnerError::validation(format!(
                "crop rectangle {phys_rect:?} is empty"
            )));
        }
        let x0 = phys_rect[0].max(0);
        let y0 = phys_rect[1].max(0);
        let x1 = phys_rect[0].saturating_add(phys_rect[2]).min(width as i32);
        let y1 = phys_rect[1].saturating_add(phys_rect[3]).min(height as i32);
        if x1 <= x0 || y1 <= y0 {
            return Err(RunnerError::validation(format!(
                "crop rectangle {phys_rect:?} is outside {width}x{height}"
            )));
        }
        let out_path = Path::new(args.value("--out").unwrap_or("snap.png"));
        let mut renderer = HeadlessRenderer::new(width, height)
            .map_err(|error| RunnerError::toolchain(error.to_string()))?;
        let _textures = upload_assets(&app, &mut renderer)?;
        let viewport = Some(fit_viewport(width, height, canvas_f[0] / canvas_f[1]));
        renderer.render(
            app.clear_color(),
            &app.quads(),
            canvas,
            app.camera_view(),
            viewport,
        );
        if let Some((mut tree, theme, font)) = mp_runtime::ui::styled_ui_for(&app) {
            mp_runtime::ui::prepare_ui(&mut tree, &app, canvas);
            mp_runtime::ui::render_headless_ui(
                &mut renderer,
                &tree,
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
            .map_err(|error| RunnerError::toolchain(error.to_string()))?;
        let (cw, ch, cropped) =
            crop_rgba(&rgba, width, height, phys_rect).map_err(RunnerError::validation)?;
        mp_tools::write_png(out_path, cw, ch, &cropped).map_err(|e| {
            RunnerError::asset(format!("could not write {}: {e}", out_path.display()))
        })?;
        payload["out"] = json!(out_path.display().to_string());
        payload["width"] = json!(cw);
        payload["height"] = json!(ch);
        payload["crop_rect"] = json!(phys_rect);
    }
    if args.flag("--json") {
        print_json_capped(&payload, args.flag("--verbose"));
    }
    Ok(())
}
