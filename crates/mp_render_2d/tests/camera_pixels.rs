use mp_core::Color;
use mp_render_2d::{CameraView, HeadlessRenderer, QuadBatch, QuadInstance, ScissorRect};

#[test]
fn rotated_world_and_screen_ui_keep_disjoint_uploads_and_scissors() {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let camera = CameraView {
        x: 100.,
        y: 100.,
        zoom: 2.,
        rotation_rad: std::f32::consts::FRAC_PI_2,
    };
    h.render_with(Color::BLACK, |gpu, encoder, view, r, batch| {
        batch.clear();
        batch.push(QuadInstance::circle([100., 84.], 3., [1., 0., 0., 1.]));
        r.render(
            &gpu.device,
            &gpu.queue,
            encoder,
            view,
            (128, 128),
            camera,
            None,
            batch,
        );
        let mut ui = QuadBatch::new();
        let mut q = QuadInstance::circle([96., 96.], 12., [0., 1., 0., 1.]);
        q.set_screen_space(true);
        ui.push(q);
        r.render_scissored_at(
            &gpu.device,
            &gpu.queue,
            encoder,
            view,
            (128, 128),
            camera,
            None,
            &mut ui,
            Some(ScissorRect {
                x: 96,
                y: 84,
                width: 16,
                height: 24,
            }),
            1,
        );
        ui.clear();
        let mut q = QuadInstance::circle([16., 16.], 4., [0., 0., 1., 1.]);
        q.set_screen_space(true);
        ui.push(q);
        r.render_scissored_at(
            &gpu.device,
            &gpu.queue,
            encoder,
            view,
            (128, 128),
            camera,
            None,
            &mut ui,
            None,
            2,
        );
    });
    let pixels = h.read_rgba().unwrap();
    let pixel = |x: usize, y: usize| &pixels[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
    assert_eq!(pixel(32, 64), [255, 0, 0, 255]);
    assert_eq!(pixel(99, 96), [0, 255, 0, 255]);
    assert_eq!(pixel(92, 96), [0, 0, 0, 255]);
    assert_eq!(pixel(16, 16), [0, 0, 255, 255]);
}

#[test]
fn fit_design_scales_design_pixels_into_the_canvas() {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let camera = CameraView::fit_design((64, 64), (128, 128));
    h.render(
        Color::BLACK,
        &[QuadInstance::circle([16., 16.], 4., [1., 0., 0., 1.])],
        (128, 128),
        camera,
        None,
    );
    let pixels = h.read_rgba().unwrap();
    let pixel = |x: usize, y: usize| &pixels[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
    assert_eq!(pixel(32, 32), [255, 0, 0, 255]);
    assert_eq!(pixel(100, 100), [0, 0, 0, 255]);
}

#[test]
fn fit_design_keeps_pillarbox_margins_clear() {
    let mut h = HeadlessRenderer::new(192, 128).unwrap();
    let camera = CameraView::fit_design((64, 64), (192, 128));
    h.render(
        Color::BLACK,
        &[QuadInstance::circle([32., 32.], 4., [1., 0., 0., 1.])],
        (192, 128),
        camera,
        None,
    );
    let pixels = h.read_rgba().unwrap();
    let pixel = |x: usize, y: usize| &pixels[(y * 192 + x) * 4..(y * 192 + x) * 4 + 4];
    assert_eq!(pixel(96, 64), [255, 0, 0, 255]);
    assert_eq!(pixel(8, 64), [0, 0, 0, 255]);
    assert_eq!(pixel(184, 64), [0, 0, 0, 255]);
}

#[test]
fn distinct_cameras_in_one_encoder_keep_their_viewport_uniforms() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut b1 = QuadBatch::new();
    b1.push(QuadInstance::circle([0.0, 0.0], 6.0, [1.0, 0.0, 0.0, 1.0]));
    let mut b2 = QuadBatch::new();
    b2.push(QuadInstance::circle([0.0, 0.0], 6.0, [0.0, 1.0, 0.0, 1.0]));
    let cam1 = CameraView {
        x: 0.0,
        y: 0.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let cam2 = CameraView {
        x: 16.0,
        y: 0.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    h.render_with(Color::BLACK, |gpu, encoder, view, renderer, _| {
        renderer.render_scissored_at(
            &gpu.device,
            &gpu.queue,
            encoder,
            view,
            (64, 64),
            cam1,
            None,
            &mut b1,
            None,
            0,
        );
        renderer.render_scissored_at(
            &gpu.device,
            &gpu.queue,
            encoder,
            view,
            (64, 64),
            cam2,
            None,
            &mut b2,
            None,
            1,
        );
    });
    let pixels = h.read_rgba().unwrap();
    let px = |x: usize, y: usize| {
        let i = (y * 64 + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let red = px(32, 32);
    let green = px(16, 32);
    assert!(
        red[0] > 200 && red[1] < 30 && red[2] < 30,
        "first camera quad must be red at the centre: {red:?}"
    );
    assert!(
        green[0] < 30 && green[1] > 200 && green[2] < 30,
        "second camera quad must be green at x=16: {green:?}"
    );
}
