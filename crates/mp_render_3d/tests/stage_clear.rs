//! Exercise the actual list recorder and 3D attachment load operation.
use mp_render::{Color, FrameContext, GpuBackend, LoadOp, TextureFormat, record_pipeline_list};
use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance, RenderPipeline2D};
use mp_render_3d::{Pipeline3DConfig, Renderer3D};

#[test]
fn first_3d_stage_uses_frame_clear_color() {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    // Sentinel pre-clear differs from stage clear_color to prove the 3D stage performed the clear.
    let sentinel = Color::rgb(0.0, 0.0, 1.0);
    let stage_clear = Color::rgb(0.25, 0.25, 0.25);
    h.render_with(sentinel, |backend, cmd, target, r2, batch| {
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
            clear_color: stage_clear,
        };
        record_pipeline_list(&mut f, stage_clear, &mut [&mut r, &mut p]);
    });
    let pixels = h.read_rgba().unwrap();
    let marker = (12 * 128 + 12) * 4;
    let center = (64 * 128 + 64) * 4;
    assert_eq!(&pixels[marker..marker + 4], &[255, 0, 0, 255]);
    assert!(
        pixels[..4] != [0, 0, 255, 255],
        "corner must reflect stage clear_color, not sentinel blue"
    );
    assert!(
        (55..=75).contains(&pixels[0]) && pixels[0] == pixels[1] && pixels[1] == pixels[2],
        "corner should be sRGB gray stage clear (~64), got {:?}",
        &pixels[..4]
    );
    assert_ne!(
        &pixels[center..center + 3],
        &pixels[..3],
        "center pixel must belong to the rendered 3D cube"
    );
    r.destroy(h.backend_mut());
}
#[test]
fn later_3d_stage_preserves_existing_2d_pixels() {
    check(false, 1);
}
#[test]
fn later_3d_stage_with_msaa_4x_preserves_existing_2d_pixels() {
    check(false, 4);
}
fn check(first: bool, sample_count: u32) {
    let mut h = HeadlessRenderer::new(128, 128).unwrap();
    let cfg = Pipeline3DConfig {
        sample_count,
        ..Default::default()
    };
    let mut r =
        Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8UnormSrgb, cfg).unwrap();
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
        let center = (64 * 128 + 64) * 4;
        assert_eq!(&pixels[marker..marker + 4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[..4], &[0, 0, 0, 255]);
        assert_ne!(
            &pixels[center..center + 3],
            &[0, 0, 0],
            "3D cube should render over background (sample_count={sample_count})"
        );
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
