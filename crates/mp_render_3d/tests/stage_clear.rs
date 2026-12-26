//! Exercise the actual list recorder and 3D attachment load operation.
use mp_render::{Color, FrameContext, GpuBackend, LoadOp, TextureFormat, record_pipeline_list};
use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance, RenderPipeline2D};
use mp_render_3d::Renderer3D;

#[test]
fn first_3d_stage_uses_frame_clear_color() {
    check(true)
}
#[test]
fn later_3d_stage_preserves_existing_2d_pixels() {
    check(false)
}
fn check(first: bool) {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let clear_color = Color::rgb(0.25, 0.25, 0.25);
    {
        h.render_with(Color::BLACK, |backend, cmd, target, r2, batch| {
            batch.clear();
            batch.push(QuadInstance::circle([12., 12.], 8., [1., 0., 0., 1.]));
            let mut p = RenderPipeline2D::new(
                r2,
                batch,
                CameraView {
                    x: 64.,
                    y: 64.,
                    zoom: 1.,
                    rotation_rad: 0.,
                },
                None,
            );
            let mut f = FrameContext {
                backend,
                cmd,
                target,
                format: TextureFormat::Rgba8UnormSrgb,
                width: 128,
                height: 128,
                clear_this_pass: false,
                clear_color,
            };
            if first {
                record_pipeline_list(&mut f, Color::BLACK, &mut [&mut r, &mut p]);
            } else {
                record_pipeline_list(&mut f, Color::BLACK, &mut [&mut p, &mut r]);
            }
        });
        let pixels = h.read_rgba().unwrap();
        let marker = (12 * 128 + 12) * 4;
        assert_eq!(&pixels[marker..marker + 4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[..4], &[0, 0, 0, 255]);
    }
    r.destroy(h.backend_mut());
}

#[test]
fn standalone_3d_explicit_load_remains_authoritative() {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame(backend, cmd, target, 128, 128, LoadOp::Clear(Color::WHITE));
    });
    assert_eq!(&h.read_rgba().unwrap()[..4], &[255; 4]);
    r.destroy(h.backend_mut());
}

#[test]
fn valid_3d_frame_leaves_no_gpu_error() {
    let _ = mp_render::take_gpu_error();
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame(backend, cmd, target, 64, 64, LoadOp::Clear(Color::BLACK));
    });
    assert!(mp_render::take_gpu_error().is_none());
    assert!(!h.backend().take_depth_failed());
    r.destroy(h.backend_mut());
}

#[test]
fn depth_failure_is_scoped_to_one_gpu_context() {
    let a = HeadlessRenderer::new(8, 8).unwrap();
    let b = HeadlessRenderer::new(8, 8).unwrap();
    a.backend().mark_depth_failed();
    assert!(!b.backend().take_depth_failed());
    assert!(a.backend().take_depth_failed());
    assert!(!a.backend().take_depth_failed());
}

#[test]
fn failed_depth_clears_first_stage_and_preserves_overlay() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    for (load, expected) in [
        (LoadOp::Clear(Color::WHITE), [255; 4]),
        (LoadOp::Load, [0, 0, 0, 255]),
    ] {
        h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
            r.begin_frame();
            r.draw_frame(backend, cmd, target, u32::MAX, 8, load);
        });
        assert_eq!(&h.read_rgba().unwrap()[..4], &expected);
        assert!(r.depth_failed());
        assert!(h.backend().take_depth_failed());
    }
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame(backend, cmd, target, 8, 8, LoadOp::Load);
    });
    assert!(!r.depth_failed());
    assert!(!h.backend().take_depth_failed());
    r.destroy(h.backend_mut());
}
