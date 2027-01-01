//! Headless GPU parity tests for sRGB vs non-sRGB targets and 2D resource hygiene.

use mp_render::{
    Color, CommandList, GpuBackend, HeadlessRecorderBackend, RenderTargetDesc, RenderTargetRef,
    TextureFormat, color_from_srgb_u8,
};
use mp_render_2d::{
    CameraView, HeadlessRenderer, QuadBatch, QuadInstance, Renderer2D, Texture2D, ViewportRect,
    fit_viewport,
};

#[test]
fn clear_and_quad_color_match_between_srgb_and_unorm_targets() {
    let mut h = HeadlessRenderer::new(16, 16).expect("headless");
    let srgb_rt = h
        .backend_mut()
        .create_render_target(&RenderTargetDesc {
            label: "quad-srgb",
            width: 16,
            height: 16,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        })
        .expect("srgb rt");
    let unorm_rt = h
        .backend_mut()
        .create_render_target(&RenderTargetDesc {
            label: "quad-unorm",
            width: 16,
            height: 16,
            color_format: TextureFormat::Rgba8Unorm,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        })
        .expect("unorm rt");

    let mut r_srgb =
        Renderer2D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).expect("r_srgb");
    let mut r_unorm = Renderer2D::new(h.backend_mut(), TextureFormat::Rgba8Unorm).expect("r_unorm");
    let cam = CameraView {
        x: 8.0,
        y: 8.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };

    for (bg_hex, panel_hex) in [
        ([0x36u8, 0x33, 0x3F, 0xFF], [0xE8u8, 0xC1, 0x70, 0xFF]),
        ([0x1Bu8, 0x1E, 0x2B, 0xFF], [0x36u8, 0x33, 0x3F, 0xFF]),
    ] {
        let bg = color_from_srgb_u8(bg_hex[0], bg_hex[1], bg_hex[2], bg_hex[3]);
        let panel_lin =
            color_from_srgb_u8(panel_hex[0], panel_hex[1], panel_hex[2], panel_hex[3]).to_linear();
        let mut batch = QuadBatch::with_capacity(2);
        let mut panel =
            QuadInstance::sdf([8.0, 8.0], [4.0, 4.0], 0.0, 0.0, panel_lin, panel_lin, 0.0);
        panel.set_screen_space(true);
        batch.push(panel);

        let mut cmd = CommandList::new();
        r_srgb.begin_frame();
        r_unorm.begin_frame();
        cmd.clear_target("bg-srgb", RenderTargetRef::Offscreen(srgb_rt.id), bg);
        r_srgb.record(
            h.backend_mut(),
            &mut cmd,
            RenderTargetRef::Offscreen(srgb_rt.id),
            (16, 16),
            cam,
            None,
            &mut batch,
        );
        cmd.clear_target("bg-unorm", RenderTargetRef::Offscreen(unorm_rt.id), bg);
        r_unorm.record(
            h.backend_mut(),
            &mut cmd,
            RenderTargetRef::Offscreen(unorm_rt.id),
            (16, 16),
            cam,
            None,
            &mut batch,
        );
        h.backend_mut().submit(&cmd).expect("submit");

        let srgb_px = h
            .backend()
            .read_render_target_rgba(srgb_rt.id)
            .expect("read srgb");
        let unorm_px = h
            .backend()
            .read_render_target_rgba(unorm_rt.id)
            .expect("read unorm");

        let sample = |buf: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 16 + x) * 4;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        for (label, pos, expected) in [("bg", (1, 1), bg_hex), ("panel", (8, 8), panel_hex)] {
            let s = sample(&srgb_px, pos.0, pos.1);
            let u = sample(&unorm_px, pos.0, pos.1);
            for ch in 0..4 {
                assert!(
                    s[ch].abs_diff(expected[ch]) <= 1,
                    "{label} srgb ch {ch}: got {s:?}, expected {expected:?}"
                );
                assert!(
                    u[ch].abs_diff(expected[ch]) <= 1,
                    "{label} unorm ch {ch}: got {u:?}, expected {expected:?}"
                );
                assert!(
                    s[ch].abs_diff(u[ch]) <= 1,
                    "{label} parity ch {ch}: srgb={s:?} unorm={u:?}"
                );
            }
        }
    }

    let backend = h.backend_mut();
    r_srgb.destroy(backend);
    r_unorm.destroy(backend);
    backend.destroy_render_target(unorm_rt.id);
    backend.destroy_render_target(srgb_rt.id);
}

#[test]
fn zero_viewport_and_scene_switch_hygiene_leave_zero_live_handles() {
    assert_eq!(
        fit_viewport(0, 0, 1.0),
        ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(fit_viewport(0, 100, 1.0).width, 0.0);
    assert_eq!(fit_viewport(100, 0, 1.0).height, 0.0);

    let mut backend = HeadlessRecorderBackend::new();
    let mut r = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).expect("r");
    let tex = Texture2D::white(&mut backend).expect("tex");
    let slot = r.register_texture(&mut backend, tex.id).expect("slot");

    let mut batch = QuadBatch::with_capacity(4);
    batch.push(QuadInstance::sprite(
        [10.0, 10.0],
        [4.0, 4.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        Color::WHITE.to_linear(),
        slot,
        0.0,
    ));
    assert_eq!(batch.draw_ranges().len(), 1);

    let mut cmd = CommandList::new();
    r.begin_frame();
    // Zero-size viewport must skip cleanly without emitting passes.
    r.record(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        (64, 64),
        CameraView::default(),
        Some(ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 64.0,
        }),
        &mut batch,
    );
    assert!(cmd.passes().is_empty());

    // Normal frame marks cursors active, then remove_texture defers bind-group destroy.
    r.record(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        (64, 64),
        CameraView::default(),
        None,
        &mut batch,
    );
    assert_eq!(cmd.passes().len(), 1);
    let bgs_during = backend.live_bind_groups();
    assert!(r.remove_texture(&mut backend, slot));
    assert_eq!(
        backend.live_bind_groups(),
        bgs_during,
        "mid-frame removal must defer bind group destroy"
    );

    // Scene switch clears batch and ranges; empty frame flushes deferred handles.
    batch.clear();
    assert!(batch.draw_ranges().is_empty());
    cmd.reset();
    r.begin_frame();
    r.record(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        (64, 64),
        CameraView::default(),
        None,
        &mut batch,
    );
    assert_eq!(backend.live_bind_groups(), bgs_during - 1);

    tex.destroy(&mut backend);
    r.destroy(&mut backend);
    assert_eq!(backend.live_textures(), 0);
    assert_eq!(backend.live_buffers(), 0);
    assert_eq!(backend.live_bind_groups(), 0);
    assert_eq!(backend.live_pipelines(), 0);
}
