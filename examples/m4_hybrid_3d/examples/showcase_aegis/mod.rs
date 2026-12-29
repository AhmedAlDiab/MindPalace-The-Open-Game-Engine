//! Entry orchestration for the Aegis Protocol 1280x720 isometric 3D showcase.

mod arena;
mod hud;
mod hud_bar;
mod hud_common;
mod lighting;
mod materials;
mod mechs;
mod mesh_builder;
mod mesh_shapes;
mod textures;

use std::path::Path;
use std::process::ExitCode;

use mp_core::Color;
use mp_platform::FsAssetSource;
use mp_render::TextureFormat;
use mp_render_2d::{
    BlendMode2D, CameraView, Font, HeadlessRenderer, Material2dCache, MaterialQuadUniform,
    MaterialUniform, PolygonBatch, PolygonPipeline, QuadInstance, push_trail,
};
use mp_render_3d::{DepthOps3D, DrawList3D, Pipeline3DConfig, Renderer3D};

use self::arena::AegisArena;
use self::materials::AegisMaterials;
use self::mechs::{AegisMechs, RAIDER1_CHEST, VANGUARD_MUZZLE};
use self::textures::AegisTextures;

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
    let cfg = Pipeline3DConfig {
        sample_count: 4,
        ..Default::default()
    };
    let mut r3d = match Renderer3D::with_config(headless.backend_mut(), format, cfg) {
        Ok(r) => r,
        Err(e) => return fail(e, 4),
    };
    let textures = match AegisTextures::generate(headless.backend_mut()) {
        Ok(t) => t,
        Err(e) => return fail(e, 4),
    };
    let mats = match AegisMaterials::build(&mut r3d, headless.backend_mut(), &textures) {
        Ok(m) => m,
        Err(e) => return fail(e, 4),
    };
    let source = FsAssetSource::new(env!("CARGO_MANIFEST_DIR"));
    let font = match Font::load_from_source(headless.backend_mut(), &source, FONT_PATH) {
        Ok(f) => f,
        Err(e) => return fail(e, 2),
    };
    let font_slot = headless
        .register_texture(font.texture.id)
        .expect("font slot");
    let glow_slot = headless
        .register_texture(textures.glow_2d.id)
        .expect("glow slot");

    let mut mat2d = Material2dCache::new(format);
    if let Err(e) = mat2d.load_or_reload(headless.backend_mut(), "sky.wgsl", lighting::SKY_WGSL) {
        return fail(e, 4);
    }
    let mut poly = match PolygonPipeline::new(headless.backend_mut(), format) {
        Ok(p) => p,
        Err(e) => return fail(e, 4),
    };

    let arena = AegisArena::build(headless.backend_mut());
    let mechs = AegisMechs::build(headless.backend_mut());
    let mut draw_list = DrawList3D::with_capacity(32, 8, 32);
    arena.push_draws(&mut draw_list, &mats);
    mechs.push_draws(&mut draw_list, &mats);

    let cam3d = lighting::camera();
    let dir_light = lighting::dusk_sun();
    let rig = lighting::light_rig();
    let vp = [WIDTH as f32, HEIGHT as f32];

    // Projected plasma targeting arc & additive muzzle/impact bloom.
    let mut fx_poly = PolygonBatch::new();
    let mut fx_quads = Vec::new();
    if let (Some(a), Some(b)) = (
        cam3d.project_to_canvas(vp, VANGUARD_MUZZLE),
        cam3d.project_to_canvas(vp, RAIDER1_CHEST),
    ) {
        let mut pts = Vec::with_capacity(17);
        for i in 0..=16 {
            let t = i as f32 / 16.0;
            pts.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t - 42.0 * 4.0 * t * (1.0 - t),
            ]);
        }
        push_trail(
            &mut fx_poly,
            &pts,
            12.0,
            5.0,
            [0.18, 0.90, 1.0, 0.55],
            [1.0, 0.58, 0.16, 0.85],
        );
        push_trail(
            &mut fx_poly,
            &pts,
            4.0,
            2.0,
            [0.95, 1.0, 1.0, 0.96],
            [1.0, 0.95, 0.72, 0.96],
        );
        let mut gm = QuadInstance::sprite(
            a,
            [120.0, 120.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [0.18, 0.92, 1.0, 0.72],
            glow_slot,
            2.0,
        );
        gm.set_blend_mode(BlendMode2D::Additive);
        let mut gi = QuadInstance::sprite(
            b,
            [110.0, 110.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 0.42, 0.16, 0.72],
            glow_slot,
            2.0,
        );
        gi.set_blend_mode(BlendMode2D::Additive);
        fx_quads.extend([gm, gi]);
    }
    let mut hud_quads = Vec::new();
    hud::build_hud(&font, font_slot, &cam3d, vp, &mut hud_quads);

    let cam2d = CameraView {
        x: WIDTH as f32 * 0.5,
        y: HEIGHT as f32 * 0.5,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let sky_q = MaterialQuadUniform {
        center_size: [640.0, 360.0, WIDTH as f32, HEIGHT as f32],
        color: [1.0; 4],
        rot: [0.0; 4],
    };
    let sky_u = MaterialUniform::from_array([
        0.22,
        0.68,
        WIDTH as f32 / HEIGHT as f32,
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

    headless.gpu().take_depth_failed();
    headless.render_with(
        Color::rgb(0.05, 0.03, 0.08),
        |backend, cmd, target, r2d, batch| {
            mat2d.begin_frame();
            poly.begin_frame();
            mat2d.get_mut("sky.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam2d,
                None,
                sky_q,
                sky_u,
            );
            r3d.begin_frame();
            r3d.draw_list_lit(
                backend,
                cmd,
                target,
                WIDTH,
                HEIGHT,
                &cam3d,
                &dir_light,
                &rig,
                &mut draw_list,
                mp_render::LoadOp::Load,
                DepthOps3D::CLEAR_DISCARD,
            );
            poly.record_ex(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam2d,
                None,
                &fx_poly,
                BlendMode2D::Additive,
                mp_render_2d::MaskMode::None,
                None,
                0,
            );
            batch.clear();
            batch.extend(fx_quads.iter().copied());
            r2d.record(backend, cmd, target, (WIDTH, HEIGHT), cam2d, None, batch);
            batch.clear();
            batch.extend(hud_quads.iter().copied());
            r2d.record(backend, cmd, target, (WIDTH, HEIGHT), cam2d, None, batch);
        },
    );

    if r3d.last_truncated_shadow_casters() > 0 {
        return fail("shadow casters truncated", 4);
    }
    if headless.gpu().take_depth_failed() {
        return fail("3D depth target failed", 4);
    }
    let rgba = match headless.read_rgba() {
        Ok(b) => b,
        Err(e) => return fail(e, 4),
    };
    let stats = mp_tools::pixel_stats(&rgba, [13, 8, 20, 255]);
    println!(
        "aegis-protocol {WIDTH}x{HEIGHT}: non_bg={} distinct={}",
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
    mechs.destroy(headless.backend_mut());
    arena.destroy(headless.backend_mut());
    textures.destroy(headless.backend_mut());
    font.texture.destroy(headless.backend_mut());
    r3d.destroy(headless.backend_mut());
    println!("wrote {}", out.display());
    ExitCode::SUCCESS
}
