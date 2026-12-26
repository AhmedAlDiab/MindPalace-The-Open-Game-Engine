//! Headless GPU pixel proof for `Material2dCache` uniforms and safe hot reload.

use mp_core::Color;
use mp_render::TextureFormat;
use mp_render_2d::{
    CameraView, HeadlessRenderer, Material2dCache, MaterialQuadUniform, MaterialUniform,
};

fn cam() -> CameraView {
    CameraView {
        x: 32.0,
        y: 32.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    }
}

fn px(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * 64 + x) * 4;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

#[test]
fn material_uniform_modulates_pixels_and_bad_reload_keeps_previous_pipeline() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let mut cache = Material2dCache::new(TextureFormat::Rgba8UnormSrgb);
    let good = "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }";
    cache
        .load_or_reload(h.backend_mut(), "tint.wgsl", good)
        .expect("compile good");

    let quad = MaterialQuadUniform {
        center_size: [32.0, 32.0, 40.0, 40.0],
        color: [1.0, 1.0, 1.0, 1.0],
        rot: [0.0; 4],
    };
    let params = MaterialUniform::from_array([
        1.0, 0.25, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ]);
    h.render_with(
        Color::new(0.0, 0.0, 0.0, 1.0),
        |backend, cmd, target, _, _| {
            cache.get_mut("tint.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (64, 64),
                cam(),
                None,
                quad,
                params,
            );
        },
    );
    let p1 = px(&h.read_rgba().expect("read1"), 32, 32);
    assert!(
        p1[0] > 220 && p1[1] > 100 && p1[2] < 20,
        "unexpected {p1:?}"
    );

    assert!(
        cache
            .load_or_reload(h.backend_mut(), "tint.wgsl", "fn fs_material() { broken }")
            .is_err()
    );
    h.render_with(
        Color::new(0.0, 0.0, 0.0, 1.0),
        |backend, cmd, target, _, _| {
            cache.get_mut("tint.wgsl").unwrap().record_quad(
                backend,
                cmd,
                target,
                (64, 64),
                cam(),
                None,
                quad,
                params,
            );
        },
    );
    let p2 = px(&h.read_rgba().expect("read2"), 32, 32);
    assert_eq!(p1, p2, "last valid pipeline must remain active");
}

#[test]
fn two_draws_in_one_encoder_keep_own_uniforms_and_rebuild_bind_groups() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let mut cache = Material2dCache::new(TextureFormat::Rgba8UnormSrgb);
    let good = "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }";
    cache
        .load_or_reload(h.backend_mut(), "tint.wgsl", good)
        .expect("compile good");
    let first = MaterialQuadUniform {
        center_size: [16.0, 32.0, 16.0, 16.0],
        color: [1.0, 0.0, 0.0, 1.0],
        rot: [0.0; 4],
    };
    let second = MaterialQuadUniform {
        center_size: [48.0, 32.0, 16.0, 16.0],
        color: [0.0, 0.0, 1.0, 1.0],
        rot: [0.0; 4],
    };
    let params = MaterialUniform::from_array([1.0; 16]);
    let render_pair = |h: &mut HeadlessRenderer, cache: &mut Material2dCache| {
        h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
            let pipe = cache.get_mut("tint.wgsl").unwrap();
            pipe.begin_frame();
            pipe.record_quad(backend, cmd, target, (64, 64), cam(), None, first, params);
            pipe.record_quad(backend, cmd, target, (64, 64), cam(), None, second, params);
        });
    };
    render_pair(&mut h, &mut cache);
    let pixels = h.read_rgba().expect("read");
    let red = px(&pixels, 16, 32);
    let blue = px(&pixels, 48, 32);
    assert!(
        red[0] > 200 && red[1] < 30 && red[2] < 30,
        "first quad must keep its red uniform: {red:?}"
    );
    assert!(
        blue[0] < 30 && blue[1] < 30 && blue[2] > 200,
        "second quad must keep its blue uniform: {blue:?}"
    );

    assert!(
        cache
            .rebuild_for_format(h.backend_mut(), TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(cache.format(), TextureFormat::Rgba8UnormSrgb);
    assert!(
        cache
            .rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8Unorm)
            .is_ok()
    );
    assert_eq!(cache.format(), TextureFormat::Rgba8Unorm);
    assert!(
        cache
            .rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8UnormSrgb)
            .is_ok()
    );
    assert_eq!(cache.format(), TextureFormat::Rgba8UnormSrgb);

    render_pair(&mut h, &mut cache);
    let pixels = h.read_rgba().expect("read after rebuild");
    let red = px(&pixels, 16, 32);
    let blue = px(&pixels, 48, 32);
    assert!(
        red[0] > 200 && red[1] < 30 && red[2] < 30,
        "first quad must stay red after format round trip: {red:?}"
    );
    assert!(
        blue[0] < 30 && blue[1] < 30 && blue[2] > 200,
        "second quad must stay blue after format round trip: {blue:?}"
    );
}
