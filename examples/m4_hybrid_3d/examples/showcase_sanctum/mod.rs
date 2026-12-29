//! Entry orchestration for the Obsidian Sanctum 1280x720 showcase render.

mod architecture;
mod characters;
mod hud;
mod hud_skills;
mod lighting;
mod materials;
mod mesh_builder;
mod mesh_shapes;
mod mod_types;
mod props;
mod textures;
mod textures_fx;

use std::path::Path;
use std::process::ExitCode;

use mp_core::Color;
use mp_platform::FsAssetSource;
use mp_render::TextureFormat;
use mp_render_2d::{
    BlendMode2D, CameraView, Font, HeadlessRenderer, Material2dCache, MaterialQuadUniform,
    MaterialUniform, QuadInstance,
};
use mp_render_3d::{DepthOps3D, DrawList3D, Pipeline3DConfig, Renderer3D};

use self::architecture::SanctumMeshes;
use self::characters::SanctumCharacters;
use self::textures::SanctumTextures;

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
    let textures = match SanctumTextures::generate(headless.backend_mut()) {
        Ok(t) => t,
        Err(e) => return fail(e, 4),
    };
    let mats = match materials::create_materials(&mut r3d, headless.backend_mut(), &textures) {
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

    let arch = SanctumMeshes::build(headless.backend_mut());
    let chars = SanctumCharacters::build(headless.backend_mut());
    let mut draw_list = DrawList3D::with_capacity(64, 16, 128);
    arch.push_draws(&mut draw_list, &mats);
    chars.push_draws(&mut draw_list, &mats);

    let cam3d = lighting::camera();
    let dir_light = lighting::moonlight();
    let rig = lighting::light_rig();
    let mut glow_quads = Vec::new();
    for (world_pos, size, color) in lighting::glow_anchors() {
        if let Some(screen) = cam3d.project_to_canvas([WIDTH as f32, HEIGHT as f32], world_pos) {
            let mut q = QuadInstance::sprite(
                screen,
                [size, size],
                0.0,
                [0.0, 0.0, 1.0, 1.0],
                color,
                glow_slot,
                1.0,
            );
            q.set_blend_mode(BlendMode2D::Additive);
            glow_quads.push(q);
        }
    }
    let mut hud_quads = Vec::new();
    hud::build_hud(&font, font_slot, &mut hud_quads);

    let cam2d = CameraView {
        x: WIDTH as f32 * 0.5,
        y: HEIGHT as f32 * 0.5,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let sky_quad = MaterialQuadUniform {
        center_size: [
            WIDTH as f32 * 0.5,
            HEIGHT as f32 * 0.5,
            WIDTH as f32,
            HEIGHT as f32,
        ],
        color: [1.0; 4],
        rot: [0.0; 4],
    };
    let sky_params = MaterialUniform::from_array([
        0.415,
        0.305,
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
        Color::rgb(0.02, 0.03, 0.08),
        |backend, cmd, target, r2d, batch| {
            mat2d.begin_frame();
            mat2d.get_mut("sky.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (WIDTH, HEIGHT),
                cam2d,
                None,
                sky_quad,
                sky_params,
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
            batch.clear();
            batch.extend(glow_quads.iter().copied());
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
    let stats = mp_tools::pixel_stats(&rgba, [5, 8, 20, 255]);
    println!(
        "obsidian-sanctum {WIDTH}x{HEIGHT}: non_bg={} distinct={}",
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
    chars.destroy(headless.backend_mut());
    arch.destroy(headless.backend_mut());
    textures.destroy(headless.backend_mut());
    font.texture.destroy(headless.backend_mut());
    r3d.destroy(headless.backend_mut());
    println!("wrote {}", out.display());
    ExitCode::SUCCESS
}
