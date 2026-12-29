//! Orchestration for the Lantern Harbor 1280x720 custom-WGSL 2D showcase.

mod atlas_buildings;
mod atlas_characters;
mod atlas_props;
mod atlas_tiles;
mod canvas;
mod hud;
mod hud_hotbar;
mod scene;
mod scene_fx;
mod shaders;

use std::path::Path;
use std::process::ExitCode;

use mp_core::Color;
use mp_platform::FsAssetSource;
use mp_render::TextureFormat;
use mp_render_2d::{
    CameraView, Font, HeadlessRenderer, Material2dCache, MaterialQuadUniform, MaterialUniform,
    PolygonPipeline, Texture2D,
};

use self::canvas::{ATLAS_H, ATLAS_W, AtlasCanvas};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FONT_PATH: &str = "assets/fonts/silkscreen.msdf.json";

fn fail(msg: impl std::fmt::Display, code: u8) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(code)
}

pub fn run(out: &Path) -> ExitCode {
    let mut headless = match HeadlessRenderer::new(WIDTH, HEIGHT) {
        Ok(h) => h,
        Err(e) => return fail(e, 4),
    };
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut mat2d = Material2dCache::new(format);
    for (key, src) in [
        ("sky.wgsl", shaders::SKY_WGSL),
        ("water.wgsl", shaders::WATER_WGSL),
        ("glow.wgsl", shaders::GLOW_WGSL),
    ] {
        if let Err(e) = mat2d.load_or_reload(headless.backend_mut(), key, src) {
            return fail(e, 4);
        }
    }
    let mut poly = match PolygonPipeline::new(headless.backend_mut(), format) {
        Ok(p) => p,
        Err(e) => return fail(e, 4),
    };

    let mut atlas_canvas = AtlasCanvas::new();
    atlas_tiles::paint_tiles(&mut atlas_canvas);
    atlas_buildings::paint_buildings(&mut atlas_canvas);
    atlas_props::paint_props_and_items(&mut atlas_canvas);
    let atlas_tex = match Texture2D::from_rgba8(
        headless.backend_mut(),
        ATLAS_W,
        ATLAS_H,
        &atlas_canvas.pixels,
        true,
        "harbor-atlas",
    ) {
        Ok(t) => t,
        Err(e) => return fail(e, 4),
    };
    let source = FsAssetSource::new(env!("CARGO_MANIFEST_DIR"));
    let font = match Font::load_from_source(headless.backend_mut(), &source, FONT_PATH) {
        Ok(f) => f,
        Err(e) => return fail(e, 2),
    };
    let atlas_slot = headless.register_texture(atlas_tex.id).expect("atlas slot");
    let font_slot = headless
        .register_texture(font.texture.id)
        .expect("font slot");

    let world = scene::build_scene(atlas_slot);
    let mut hud_quads = Vec::new();
    hud::build_hud(&font, font_slot, atlas_slot, &mut hud_quads);

    let cam = CameraView {
        x: WIDTH as f32 * 0.5,
        y: HEIGHT as f32 * 0.5,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let sky_q = MaterialQuadUniform {
        center_size: [640.0, 204.0, WIDTH as f32, 408.0],
        color: [1.0; 4],
        rot: [0.0; 4],
    };
    let sky_u = MaterialUniform::from_array([
        0.53,
        0.24,
        WIDTH as f32 / 408.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ]);
    let water_q = MaterialQuadUniform {
        center_size: [640.0, 562.0, WIDTH as f32, 324.0],
        color: [1.0; 4],
        rot: [0.0; 4],
    };
    let water_u = MaterialUniform::from_array([
        1.8, 0.53, 0.0, 0.0, 0.13, 0.28, 0.34, 0.56, 0.66, 0.89, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ]);

    headless.render_with(
        Color::rgb(0.01, 0.02, 0.06),
        |backend, cmd, target, r2d, batch| {
            mat2d.begin_frame();
            poly.begin_frame();
            mat2d.get_mut("sky.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam,
                None,
                sky_q,
                sky_u,
            );
            mat2d.get_mut("water.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam,
                None,
                water_q,
                water_u,
            );
            batch.clear();
            batch.extend(world.quads.iter().copied());
            r2d.record(backend, cmd, target, (WIDTH, HEIGHT), cam, None, batch);
            poly.record(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam,
                None,
                &world.ropes,
            );
            let glow_pipe = mat2d.get_mut("glow.wgsl").unwrap();
            for &(pos, size, color) in &world.glows {
                let gq = MaterialQuadUniform {
                    center_size: [pos[0], pos[1], size, size],
                    color,
                    rot: [0.0; 4],
                };
                let gu = MaterialUniform::from_array([
                    4.6, 0.55, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ]);
                glow_pipe.record_quad(backend, cmd, target, (WIDTH, HEIGHT), cam, None, gq, gu);
            }
            batch.clear();
            batch.extend(hud_quads.iter().copied());
            r2d.record(backend, cmd, target, (WIDTH, HEIGHT), cam, None, batch);
        },
    );

    let rgba = match headless.read_rgba() {
        Ok(b) => b,
        Err(e) => return fail(e, 4),
    };
    let stats = mp_tools::pixel_stats(&rgba, [3, 5, 15, 255]);
    println!(
        "lantern-harbor {WIDTH}x{HEIGHT}: non_bg={} distinct={}",
        stats.non_background, stats.distinct_colours
    );
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = mp_tools::write_png(out, WIDTH, HEIGHT, &rgba) {
        return fail(e, 2);
    }
    mat2d.destroy(headless.backend_mut());
    poly.destroy(headless.backend_mut());
    atlas_tex.destroy(headless.backend_mut());
    font.texture.destroy(headless.backend_mut());
    println!("wrote {}", out.display());
    ExitCode::SUCCESS
}
