//! Compiled-runner parity for `--ascii`, `--dom`, and `--crop`.

use std::path::Path;

use mp_render_2d::HeadlessRenderer;
use mp_runtime::GamePlugin;
use mp_runtime::viewport::canvas_rect_to_physical;
use mp_tools::png_ops::crop_rgba;
use mp_tools::snap_perception::{
    ASCII_HEIGHT, ASCII_WIDTH, CropSpec, build_dom, parse_crop_spec, render_ascii,
};
use serde_json::json;

use crate::host::render::{LayerMode, render_snapshot};
use crate::host::{
    Args, RunnerError, SIM_DEFAULT_DATE, create_output_parent, load_app_with_plugin, load_scene,
    print_json_capped, validate_ticks,
};

pub(crate) fn run_perception<G: GamePlugin + Default>(args: &Args) -> Result<(), RunnerError> {
    let scene_path = args
        .value("--scene")
        .map(Path::new)
        .or_else(|| args.positional.as_deref().map(Path::new))
        .ok_or_else(|| RunnerError::validation("snap requires --scene FILE"))?;
    let tick = validate_ticks("--tick", args.number("--tick", 0u64)?)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(scene_path)
        .map_err(RunnerError::validation)?;
    let script = args
        .value("--input")
        .map(crate::host::read_input_script)
        .transpose()?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|s| s.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let scene = load_scene(scene_path)?;
    let plugin = G::default();
    let mut app = load_app_with_plugin(scene_path.to_path_buf(), scene, seed, &plugin)?;
    let date = resolve_perception_date(
        args.value("--date")
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref())),
        defaults
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref()),
    )?;
    app.set_utc_date_override(Some(date));
    if let Some(script) = script {
        mp_runtime::replay::run_replay(&mut app, Some(script), tick);
    } else if tick == 0 {
        app.prepare_initial_frame();
    } else {
        app.run_ticks(tick);
    }
    let canvas = app.canvas_size();
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];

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
        let (rgba, _) = render_snapshot(
            &mut app,
            &plugin,
            args,
            &mut renderer,
            (width, height),
            LayerMode::All,
        )?;
        let (cw, ch, cropped) =
            crop_rgba(&rgba, width, height, phys_rect).map_err(RunnerError::validation)?;
        create_output_parent(out_path)?;
        mp_tools::write_png(out_path, cw, ch, &cropped).map_err(|e| {
            RunnerError::asset(format!("could not write {}: {e}", out_path.display()))
        })?;
        payload["out"] = json!(out_path.display().to_string());
        payload["width"] = json!(cw);
        payload["height"] = json!(ch);
        payload["crop_rect"] = json!(phys_rect);
        if args.flag("--json") {
            apply_crop_stats(&mut payload, &cropped, app.background_srgb8());
        }
    }
    if args.flag("--json") {
        print_json_capped(&payload, args.flag("--verbose"));
    } else {
        if args.flag("--ascii")
            && let Some(rows) = payload["ascii"]["rows"].as_array()
        {
            for r in rows {
                println!("{}", r.as_str().unwrap_or_default());
            }
        }
        if args.flag("--dom")
            && let Some(nodes) = payload["dom"].as_array()
        {
            for n in nodes {
                println!(
                    "{} {} {:?} visible={}",
                    n["id"], n["name"], n["rect"], n["visible"]
                );
            }
        }
        if args.value("--crop").is_some() {
            println!(
                "wrote {} ({}x{})",
                payload["out"].as_str().unwrap_or("snap.png"),
                payload["width"],
                payload["height"]
            );
        }
    }
    Ok(())
}

fn apply_crop_stats(payload: &mut serde_json::Value, cropped: &[u8], background: [u8; 4]) {
    let stats = mp_tools::pixel_stats_within(cropped, background, 1);
    payload["non_background_pixels"] = json!(stats.non_background);
    payload["blank"] = json!(stats.non_background == 0);
}

fn resolve_perception_date(
    cli_date: Option<&str>,
    default_date: Option<&str>,
) -> Result<(i32, u32, u32), RunnerError> {
    match cli_date.or(default_date) {
        Some(text) => mp_runtime::calendar::parse_utc_date(text)
            .ok_or_else(|| RunnerError::validation(format!("invalid --date value: {text}"))),
        None => Ok(SIM_DEFAULT_DATE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perception_pins_sim_default_date_when_unspecified() {
        assert_eq!(
            resolve_perception_date(None, None).unwrap(),
            SIM_DEFAULT_DATE
        );
    }

    #[test]
    fn perception_crop_json_reports_non_background_and_blank() {
        struct Empty;
        impl GamePlugin for Empty {
            fn register(&self, _: &mut mp_runtime::GameApp) {}
        }
        impl Default for Empty {
            fn default() -> Self {
                Self
            }
        }
        let dir = std::env::temp_dir().join(format!("mp-runner-perception-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("main.scene.json");
        let out = dir.join("crop.png");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"p","canvas":{"width":32,"height":32,"background":[0,0,0,1]},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[12,12]}}}]}"#,
        )
        .unwrap();
        let args = Args::parse(
            "snap",
            &[
                "--scene".into(),
                scene.display().to_string(),
                "--crop".into(),
                "0,0,16,16".into(),
                "--out".into(),
                out.display().to_string(),
                "--json".into(),
            ],
        )
        .unwrap();
        run_perception::<Empty>(&args).unwrap();
        assert!(out.is_file());
        let png = mp_tools::png_ops::read_png(&out).unwrap();
        assert_eq!((png.width, png.height), (16, 16));
        let mut payload = json!({});
        apply_crop_stats(&mut payload, &[0, 0, 0, 255], [0, 0, 0, 255]);
        assert_eq!(payload["non_background_pixels"], 0);
        assert_eq!(payload["blank"], true);
        apply_crop_stats(&mut payload, &[255, 0, 0, 255], [0, 0, 0, 255]);
        assert_eq!(payload["non_background_pixels"], 1);
        assert_eq!(payload["blank"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
