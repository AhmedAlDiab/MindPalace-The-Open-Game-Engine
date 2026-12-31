use mp_core::Color;
use mp_render::TextureFormat;
use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance, Renderer2D};

#[test]
fn mismatched_draw_retains_shader_and_texture() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer2D::new(h.backend_mut(), TextureFormat::Rgba8Unorm).unwrap();
    let texture = mp_render_2d::atlas::Texture2D::from_rgba8(
        h.backend_mut(),
        1,
        1,
        &[255, 128, 0, 255],
        false,
        "distinctive",
    )
    .unwrap();
    let slot = r.register_texture(h.backend_mut(), texture.id).unwrap();
    let source = r.shader_source().replace(
        "return finalize_output(sampled * input.color_rgba);",
        "return finalize_output(sampled.bgra * input.color_rgba);",
    );
    assert_ne!(source, r.shader_source(), "shader replacement must apply");
    assert!(r.set_shader(h.backend_mut(), &source));
    r.rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, batch| {
        batch.clear();
        batch.push(QuadInstance::sprite(
            [0., 0.],
            [16., 16.],
            0.,
            [0., 0., 1., 1.],
            [1.; 4],
            slot,
            0.,
        ));
        r.begin_frame();
        r.record(
            backend,
            cmd,
            target,
            (8, 8),
            CameraView::default(),
            None,
            batch,
        );
    });
    assert_eq!(r.format(), TextureFormat::Rgba8UnormSrgb);
    assert_eq!(r.shader_source(), source);
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 0 && p[1] > 180 && p[1] < 195 && p[2] == 255 && p[3] == 255)
    );
}

#[test]
fn all_four_quad_modes_and_clip_render_non_black_pixels() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer2D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let texture = mp_render_2d::atlas::Texture2D::from_rgba8(
        h.backend_mut(),
        4,
        4,
        &[255, 64, 32, 255].repeat(16),
        false,
        "quad-modes",
    )
    .unwrap();
    let slot = r.register_texture(h.backend_mut(), texture.id).unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, batch| {
        batch.clear();
        batch.push(QuadInstance::sprite(
            [8., 8.],
            [6., 6.],
            0.,
            [0., 0., 1., 1.],
            [1.; 4],
            slot,
            0.,
        ));
        batch.push(QuadInstance::sdf_with_layer(
            [24., 8.],
            [6., 6.],
            0.,
            2.,
            [0.2, 0.8, 0.3, 1.0],
            [1.0; 4],
            0.,
            0.,
        ));
        batch.push(QuadInstance::nine_slice(
            [8., 24.],
            [6., 6.],
            0.,
            [0., 0., 1., 1.],
            [0.25, 0.25, 0.25, 0.25],
            [1., 1., 1., 1.],
            [0.2, 0.5, 1.0, 1.0],
            slot,
            0.,
        ));
        let mut clipped = QuadInstance::sdf_with_layer(
            [24., 24.],
            [8., 8.],
            0.,
            0.,
            [1.0, 1.0, 0.0, 1.0],
            [1.0; 4],
            0.,
            0.,
        );
        clipped.set_clip_rect(Some([20., 20., 8., 8.]));
        batch.push(clipped);
        r.begin_frame();
        r.record(
            backend,
            cmd,
            target,
            (32, 32),
            CameraView {
                x: 16.0,
                y: 16.0,
                zoom: 1.0,
                rotation_rad: 0.0,
            },
            None,
            batch,
        );
    });
    let pixels = h.read_rgba().unwrap();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 32 + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert!(px(8, 8)[0] > 200, "sprite pixel: {:?}", px(8, 8));
    assert!(px(24, 8)[1] > 180, "sdf pixel: {:?}", px(24, 8));
    assert!(
        px(8, 24)[0] > 100 && px(8, 24)[2] > 80,
        "nine-slice pixel: {:?}",
        px(8, 24)
    );
    assert!(px(24, 24)[0] > 200, "clipped inside: {:?}", px(24, 24));
    assert_eq!(
        px(17, 24)[..3],
        [0, 0, 0],
        "clipped outside must stay black"
    );
}
