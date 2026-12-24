//! Headless GPU pixel proofs for blend modes, stencil masks, and fog-of-war reveal.

use mp_core::Color;
use mp_render_2d::{
    BlendMode2D, CameraView, HeadlessRenderer, MaskMode, PolygonBatch, PolygonPipeline,
    QuadInstance, RevealMaskPass, StencilMaskTarget,
};

fn cam() -> CameraView {
    CameraView {
        x: 64.0,
        y: 64.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    }
}

fn px(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * 128 + x) * 4;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

#[test]
fn additive_and_multiply_blend_modes_match_expected_pixels() {
    let mut h = HeadlessRenderer::new(128, 128).expect("headless");
    let mut q_add = QuadInstance::sdf(
        [32.0, 64.0],
        [20.0, 20.0],
        0.0,
        0.0,
        [0.0, 0.5, 0.0, 1.0],
        [0.0; 4],
        0.0,
    );
    q_add.set_blend_mode(BlendMode2D::Additive);
    assert_eq!(q_add.blend_mode(), BlendMode2D::Additive);

    let mut q_mul = QuadInstance::sdf(
        [96.0, 64.0],
        [20.0, 20.0],
        0.0,
        0.0,
        [0.2, 0.2, 0.2, 1.0],
        [0.0; 4],
        0.0,
    );
    q_mul.set_blend_mode(BlendMode2D::Multiply);
    assert_eq!(q_mul.blend_mode(), BlendMode2D::Multiply);

    h.render(
        Color::new(0.5, 0.5, 0.5, 1.0),
        &[q_add, q_mul],
        (128, 128),
        cam(),
        None,
    );
    let pixels = h.read_rgba().expect("read");
    let base = px(&pixels, 4, 4);
    let add = px(&pixels, 32, 64);
    let mul = px(&pixels, 96, 64);
    assert!(
        add[1] > base[1] + 40,
        "additive must brighten green: {base:?} vs {add:?}"
    );
    assert!(
        add[0] >= base[0].saturating_sub(2),
        "additive must keep red"
    );
    assert!(
        mul[0] < base[0] - 40,
        "multiply must darken dst: {base:?} vs {mul:?}"
    );
}

#[test]
fn stencil_mask_clips_inside_and_outside_cleanly() {
    let mut h = HeadlessRenderer::new(128, 128).expect("headless");
    let mut poly =
        PolygonPipeline::new(&h.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb).expect("pipe");
    let stencil = StencilMaskTarget::new(&h.gpu().device, 128, 128);
    let mut mask_shape = PolygonBatch::with_capacity(8, 12);
    mask_shape.push_convex_fan(
        &[[32.0, 32.0], [96.0, 32.0], [96.0, 96.0], [32.0, 96.0]],
        [0.0; 4],
    );
    let mut fill_red = PolygonBatch::with_capacity(8, 12);
    fill_red.push_convex_fan(
        &[[0.0, 0.0], [128.0, 0.0], [128.0, 128.0], [0.0, 128.0]],
        [1.0, 0.0, 0.0, 1.0],
    );
    let mut fill_blue = PolygonBatch::with_capacity(8, 12);
    fill_blue.push_convex_fan(
        &[[0.0, 0.0], [128.0, 0.0], [128.0, 128.0], [0.0, 128.0]],
        [0.0, 0.0, 1.0, 1.0],
    );

    h.render_with(Color::new(0.0, 0.0, 0.0, 1.0), |gpu, enc, view, _, _| {
        {
            let _clr = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear-stencil"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: stencil.view(),
                    depth_ops: None,
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        poly.render_ex(
            &gpu.device,
            &gpu.queue,
            enc,
            view,
            (128, 128),
            cam(),
            None,
            &mask_shape,
            BlendMode2D::Alpha,
            MaskMode::WriteMask,
            Some(stencil.view()),
            1,
        );
        poly.render_ex(
            &gpu.device,
            &gpu.queue,
            enc,
            view,
            (128, 128),
            cam(),
            None,
            &fill_red,
            BlendMode2D::Alpha,
            MaskMode::DrawInsideMask,
            Some(stencil.view()),
            1,
        );
        poly.render_ex(
            &gpu.device,
            &gpu.queue,
            enc,
            view,
            (128, 128),
            cam(),
            None,
            &fill_blue,
            BlendMode2D::Alpha,
            MaskMode::DrawOutsideMask,
            Some(stencil.view()),
            1,
        );
    });
    let pixels = h.read_rgba().expect("read");
    assert!(
        px(&pixels, 64, 64)[0] > 200 && px(&pixels, 64, 64)[2] < 20,
        "inside must be red"
    );
    assert!(
        px(&pixels, 10, 10)[2] > 200 && px(&pixels, 10, 10)[0] < 20,
        "outside must be blue"
    );
}

#[test]
fn reveal_mask_pass_supports_clear_and_persistent_fog() {
    let mut h = HeadlessRenderer::new(128, 128).expect("headless");
    let mut reveal = RevealMaskPass::new(
        &h.gpu().device,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        128,
        128,
    )
    .expect("reveal");
    let mut spot1 = PolygonBatch::with_capacity(8, 12);
    spot1.push_convex_fan(
        &[[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]],
        [1.0, 1.0, 1.0, 1.0],
    );
    let mut spot2 = PolygonBatch::with_capacity(8, 12);
    spot2.push_convex_fan(
        &[[80.0, 80.0], [120.0, 80.0], [120.0, 120.0], [80.0, 120.0]],
        [1.0, 1.0, 1.0, 1.0],
    );

    // Frame 1: clear mask + reveal spot1.
    h.render_with(Color::new(1.0, 1.0, 1.0, 1.0), |gpu, enc, view, _, _| {
        reveal.draw_reveal_shapes(
            &gpu.device,
            &gpu.queue,
            enc,
            (128, 128),
            cam(),
            &spot1,
            true,
        );
        reveal.composite_fog(&gpu.queue, enc, view, [0.0, 0.0, 0.0, 1.0]);
    });
    let f1 = h.read_rgba().expect("f1");
    assert!(px(&f1, 30, 30)[0] > 200, "spot1 revealed");
    assert!(px(&f1, 100, 100)[0] < 20, "spot2 fogged");

    // Frame 2: persistent mode (clear_mask = false) + reveal spot2 -> BOTH visible.
    h.render_with(Color::new(1.0, 1.0, 1.0, 1.0), |gpu, enc, view, _, _| {
        reveal.draw_reveal_shapes(
            &gpu.device,
            &gpu.queue,
            enc,
            (128, 128),
            cam(),
            &spot2,
            false,
        );
        reveal.composite_fog(&gpu.queue, enc, view, [0.0, 0.0, 0.0, 1.0]);
    });
    let f2 = h.read_rgba().expect("f2");
    assert!(
        px(&f2, 30, 30)[0] > 200,
        "spot1 must stay revealed in persistent mode"
    );
    assert!(px(&f2, 100, 100)[0] > 200, "spot2 must be revealed");
}

#[test]
fn reveal_mask_begin_frame_repeats_and_rebuild_for_format() {
    let mut h = HeadlessRenderer::new(128, 128).expect("headless");
    let mut reveal = RevealMaskPass::new(
        &h.gpu().device,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        128,
        128,
    )
    .expect("reveal");
    let mut spot = PolygonBatch::with_capacity(8, 12);
    spot.push_convex_fan(
        &[[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]],
        [1.0; 4],
    );
    let draw = |h: &mut HeadlessRenderer, reveal: &mut RevealMaskPass| {
        h.render_with(Color::new(1.0, 1.0, 1.0, 1.0), |gpu, enc, view, _, _| {
            reveal.draw_reveal_shapes(&gpu.device, &gpu.queue, enc, (128, 128), cam(), &spot, true);
            reveal.composite_fog(&gpu.queue, enc, view, [0.0, 0.0, 0.0, 1.0]);
        });
    };
    for _ in 0..3 {
        reveal.begin_frame();
        draw(&mut h, &mut reveal);
        let frame = h.read_rgba().expect("read");
        assert!(px(&frame, 30, 30)[0] > 200, "spot must be revealed");
        assert!(px(&frame, 100, 100)[0] < 20, "outside must be fogged");
    }
    assert!(
        reveal
            .rebuild_for_format(&h.gpu().device, wgpu::TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(reveal.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
    assert!(
        reveal
            .rebuild_for_format(&h.gpu().device, wgpu::TextureFormat::Rgba8Unorm)
            .is_ok()
    );
    assert_eq!(reveal.format(), wgpu::TextureFormat::Rgba8Unorm);
    assert!(
        reveal
            .rebuild_for_format(&h.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb)
            .is_ok()
    );
    assert_eq!(reveal.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
    reveal.begin_frame();
    draw(&mut h, &mut reveal);
    let frame = h.read_rgba().expect("read after rebuild");
    assert!(px(&frame, 30, 30)[0] > 200, "spot must stay revealed");
    assert!(px(&frame, 100, 100)[0] < 20, "fog must stay intact");
}
