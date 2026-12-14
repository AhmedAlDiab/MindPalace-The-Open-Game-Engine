use super::*;
use mp_core::Color;
use mp_render_2d::HeadlessRenderer;

#[test]
fn unchanged_depth_reuses_target_and_invalid_resize_keeps_it() {
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    let old = r.depth.as_ref().unwrap().view.clone();
    r.ensure_depth(d, 8, 8).unwrap();
    assert_eq!(r.depth.as_ref().unwrap().view, old);
    assert!(r.ensure_depth(d, u32::MAX, 8).is_err());
    assert_eq!(r.depth.as_ref().unwrap().view, old);
    r.ensure_depth(d, 8, 8).unwrap();
    assert_eq!(r.failed_depth, None);
}

#[test]
fn oversized_resize_keeps_candidate_validation_until_return() {
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    let candidate = r.depth.take();
    let view = candidate.as_ref().unwrap().view.clone();
    r.accept_depth_check(PendingDepthCheck {
        size: (8, 8),
        future: Box::pin(std::future::pending()),
        candidate,
    })
    .unwrap();
    assert!(r.ensure_depth(d, u32::MAX, 8).is_err());
    assert_eq!(r.depth.as_ref().unwrap().view, view);
    assert!(r.pending_depth_check.is_some());
    r.ensure_depth(d, 8, 8).unwrap();
    assert_eq!(r.depth.as_ref().unwrap().view, view);
    assert_eq!(r.failed_depth, None);
    let check = r.pending_depth_check.as_mut().unwrap();
    check.future = Box::pin(std::future::ready(Some(validation_error(d))));
    r.poll_depth_check(d);
    assert!(r.depth.is_none());
    assert!(r.pending_depth_check.is_none());
    assert_eq!(r.failed_depth, Some((8, 8)));
}

#[test]
fn scoped_failure_latches_clear_preserves_overlay_and_recovers() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 32, 32).unwrap();
    // A real scoped validation error exercises the asynchronous completion path
    // while retaining a usable attachment until that completion is observed.
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let _invalid = d.create_texture(&wgpu::TextureDescriptor {
        label: Some("invalid-depth-test"),
        size: wgpu::Extent3d {
            width: 0,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    r.pending_depth_check = Some(PendingDepthCheck {
        size: (32, 32),
        future: Box::pin(scope.pop()),
        candidate: None,
    });
    for _ in 0..32 {
        h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
            r.draw_frame(
                gpu,
                encoder,
                view,
                32,
                32,
                wgpu::LoadOp::Clear(wgpu::Color::WHITE),
            );
        });
        if r.failed_depth.is_some() {
            break;
        }
    }
    assert_eq!(r.failed_depth, Some((32, 32)));
    assert!(r.depth.is_none());
    assert!(r.pending_depth_check.is_none());
    assert_eq!(&h.read_rgba().unwrap()[..4], &[255; 4]);
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(gpu, encoder, view, 32, 32, wgpu::LoadOp::Load);
    });
    assert_eq!(&h.read_rgba().unwrap()[..4], &[0, 0, 0, 255]);
    r.ensure_depth(&h.gpu().device, 31, 32).unwrap();
    assert_eq!(r.failed_depth, None);
    assert_eq!(r.depth.as_ref().unwrap().size, (31, 32));
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(gpu, encoder, view, 32, 32, wgpu::LoadOp::Load);
    });
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
}

#[test]
fn pending_check_does_not_delay_mesh_draw() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(&h.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(gpu, encoder, view, 32, 32, wgpu::LoadOp::Load);
    });
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
    r.pending_depth_check = Some(PendingDepthCheck {
        size: (32, 32),
        future: Box::pin(std::future::pending()),
        candidate: None,
    });
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(gpu, encoder, view, 32, 32, wgpu::LoadOp::Load);
    });
    assert!(r.pending_depth_check.is_some());
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
}

#[test]
fn stale_completion_does_not_clear_new_target() {
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    r.ensure_depth(d, 7, 8).unwrap();
    r.pending_depth_check = Some(PendingDepthCheck {
        size: (8, 8),
        future: Box::pin(std::future::ready(Some(validation_error(d)))),
        candidate: None,
    });
    r.poll_depth_check(d);
    assert_eq!(r.depth.as_ref().unwrap().size, (7, 8));
    assert_eq!(r.failed_depth, None);
    assert!(r.pending_depth_check.is_none());
}

fn validation_error(device: &wgpu::Device) -> wgpu::Error {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _ = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("real-invalid-depth"),
        size: wgpu::Extent3d {
            width: 0,
            height: 8,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    pollster::block_on(scope.pop()).unwrap()
}

#[test]
fn immediately_ready_error_rejects_candidate_before_draw() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    assert!(
        r.create_depth(
            d,
            (8, 8),
            &wgpu::TextureDescriptor {
                label: Some("invalid-candidate"),
                size: wgpu::Extent3d {
                    width: 0,
                    height: 8,
                    depth_or_array_layers: 1
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }
        )
        .is_err()
    );
    assert!(r.depth.is_none());
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(
            gpu,
            encoder,
            view,
            8,
            8,
            wgpu::LoadOp::Clear(wgpu::Color::GREEN),
        );
    });
    assert_eq!(&h.read_rgba().unwrap()[..4], &[0, 255, 0, 255]);
}

#[test]
fn initial_pending_candidate_draws_mesh_before_success() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let d = &h.gpu().device;
    let mut source = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    source.ensure_depth(d, 32, 32).unwrap();
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    assert!(r.depth.is_none());
    r.accept_depth_check(PendingDepthCheck {
        size: (32, 32),
        future: Box::pin(std::future::pending()),
        candidate: source.depth.take(),
    })
    .unwrap();
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw_frame(gpu, encoder, view, 32, 32, wgpu::LoadOp::Load);
    });
    assert!(r.pending_depth_check.is_some());
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
    r.pending_depth_check.as_mut().unwrap().future = Box::pin(std::future::ready(None));
    r.poll_depth_check(&h.gpu().device);
    assert_eq!(r.depth.as_ref().unwrap().size, (32, 32));
    assert!(r.pending_depth_check.is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn renderer_remains_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Renderer3D>();
}

#[test]
fn format_rebuild_keeps_depth_and_uniforms() {
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    let view = r.depth.as_ref().unwrap().view.clone();
    let scene = *r.scene_uniform();
    let object = *r.object_uniform();
    r.rebuild_for_format(d, wgpu::TextureFormat::Rgba8Unorm)
        .unwrap();
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(r.depth.as_ref().unwrap().view, view);
    assert_eq!(*r.scene_uniform(), scene);
    assert_eq!(*r.object_uniform(), object);
    assert!(
        r.rebuild_for_format(d, wgpu::TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8Unorm);
}
