//! Offscreen 3D + HUD render used by `m4_hybrid_3d --snapshot`.

use std::path::Path;
use std::process::ExitCode;

use mp_platform::FsAssetSource;
use mp_render_2d::{CameraView, Font, HeadlessRenderer};
use mp_render_3d::Renderer3D;

use crate::scene;

fn fail(message: impl std::fmt::Display, code: u8) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::from(code)
}

pub fn run(path: &Path, width: u32, height: u32) -> ExitCode {
    let mut headless = match HeadlessRenderer::new(width, height) {
        Ok(headless) => headless,
        Err(error) => return fail(error, 4),
    };
    let (width, height) = headless.size();
    let format = mp_render::TextureFormat::Rgba8UnormSrgb;

    let (mut renderer3d, font) = {
        let mut backend = headless.backend().clone();
        let renderer3d = match Renderer3D::new(&mut backend, format) {
            Ok(renderer) => renderer,
            Err(error) => return fail(error, 4),
        };
        let source = FsAssetSource::new(env!("CARGO_MANIFEST_DIR"));
        let font = match Font::load_from_source(&mut backend, &source, scene::FONT_PATH) {
            Ok(font) => font,
            Err(error) => return fail(error, 2),
        };
        (renderer3d, font)
    };
    let font_slot = match headless.register_texture(font.texture.id) {
        Ok(slot) => slot,
        Err(error) => return fail(error, 4),
    };

    let aspect = width as f32 / height as f32;
    renderer3d.set_scene_uniform(scene::scene_uniform(aspect));
    renderer3d.set_object_uniform(scene::object_uniform(0.6));

    let mut quads = Vec::new();
    scene::build_hud(&font, font_slot, width, height, &mut quads);
    let camera2d = CameraView {
        x: width as f32 * 0.5,
        y: height as f32 * 0.5,
        zoom: 1.0,
        rotation_rad: 0.0,
    };

    let clear = scene::CLEAR;
    headless.gpu().take_depth_failed();
    headless.render_with(clear, |backend, cmd, target_ref, renderer2d, batch| {
        renderer3d.begin_frame();
        renderer3d.draw_frame(
            backend,
            cmd,
            target_ref,
            width,
            height,
            mp_render::LoadOp::Load,
        );
        batch.clear();
        batch.extend(quads.iter().copied());
        renderer2d.record(
            backend,
            cmd,
            target_ref,
            (width, height),
            camera2d,
            None,
            batch,
        );
    });

    if headless.gpu().take_depth_failed() {
        return fail("3D depth target failed", 4);
    }
    let rgba = match headless.read_rgba() {
        Ok(rgba) => rgba,
        Err(error) => return fail(error, 4),
    };
    let background = clear.to_srgb8();
    let stats = mp_tools::pixel_stats(&rgba, background);
    println!(
        "m4 snapshot {width}x{height}: non_background={} distinct_colours={}",
        stats.non_background, stats.distinct_colours
    );
    if stats.non_background < u64::from(width) * u64::from(height) / 20
        || stats.distinct_colours < 8
    {
        return fail("snapshot looks blank", 3);
    }
    if let Err(error) = mp_tools::write_png(path, width, height, &rgba) {
        return fail(error, 2);
    }
    println!("wrote {}", path.display());
    ExitCode::SUCCESS
}
