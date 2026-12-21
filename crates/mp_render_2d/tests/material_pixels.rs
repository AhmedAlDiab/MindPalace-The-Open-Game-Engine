//! Headless GPU pixel proof for `Material2dCache` uniforms and safe hot reload.

use mp_core::Color;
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
    let mut cache = Material2dCache::new(wgpu::TextureFormat::Rgba8UnormSrgb);
    let good = "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }";
    cache
        .load_or_reload(&h.gpu().device, "tint.wgsl", good)
        .expect("compile good");

    let quad = MaterialQuadUniform {
        center_size: [32.0, 32.0, 40.0, 40.0],
        color: [1.0, 1.0, 1.0, 1.0],
        rot: [0.0; 4],
    };
    let params = MaterialUniform::from_array([
        1.0, 0.25, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ]);
    h.render_with(Color::new(0.0, 0.0, 0.0, 1.0), |gpu, enc, view, _, _| {
        cache.get("tint.wgsl").unwrap().draw_quad(
            &gpu.queue,
            enc,
            view,
            (64, 64),
            cam(),
            None,
            quad,
            params,
        );
    });
    let p1 = px(&h.read_rgba().expect("read1"), 32, 32);
    assert!(
        p1[0] > 220 && p1[1] > 100 && p1[2] < 20,
        "unexpected {p1:?}"
    );

    // Reloading broken WGSL must fail and preserve the previous valid pipeline.
    assert!(
        cache
            .load_or_reload(&h.gpu().device, "tint.wgsl", "fn fs_material() { broken }")
            .is_err()
    );
    h.render_with(Color::new(0.0, 0.0, 0.0, 1.0), |gpu, enc, view, _, _| {
        cache.get("tint.wgsl").unwrap().draw_quad(
            &gpu.queue,
            enc,
            view,
            (64, 64),
            cam(),
            None,
            quad,
            params,
        );
    });
    let p2 = px(&h.read_rgba().expect("read2"), 32, 32);
    assert_eq!(p1, p2, "last valid pipeline must remain active");
}
