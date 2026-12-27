//! Offscreen `RenderTarget` + `RenderGraph` composition tests for `mp_render_2d`.

use mp_render::{
    Color, GpuBackend, HeadlessRecorderBackend, RenderGraph, RenderTargetDesc, RenderTargetRef,
    TextureFormat, ViewportNodeDesc, WgpuBackend,
};
use mp_render_2d::{CameraView, QuadBatch, QuadInstance, Renderer2D};

fn rt_desc(label: &str, w: u32, h: u32, readable: bool, copy_src: bool) -> RenderTargetDesc<'_> {
    RenderTargetDesc {
        label,
        width: w,
        height: h,
        color_format: TextureFormat::Rgba8UnormSrgb,
        depth_format: None,
        sample_count: 1,
        readable_by_shader: readable,
        copy_src,
    }
}

fn live_counts(b: &HeadlessRecorderBackend) -> [usize; 7] {
    [
        b.live_buffers(),
        b.live_textures(),
        b.live_samplers(),
        b.live_bind_group_layouts(),
        b.live_bind_groups(),
        b.live_pipelines(),
        b.live_render_targets(),
    ]
}

#[test]
fn headless_minimap_main_and_hud_order_and_rebuild_no_leaks() {
    let mut backend = HeadlessRecorderBackend::new();
    let base_counts = live_counts(&backend);
    let minimap = backend
        .create_render_target(&rt_desc("minimap", 64, 64, true, false))
        .unwrap();
    let mut renderer = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let slot = renderer
        .register_texture(&mut backend, minimap.color_texture)
        .unwrap();

    let cam = CameraView {
        x: 32.0,
        y: 32.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let mut mini_batch = QuadBatch::new();
    mini_batch.push(QuadInstance::circle(
        [32.0, 32.0],
        24.0,
        [0.0, 1.0, 0.0, 1.0],
    ));
    let mut hud_batch = QuadBatch::new();
    hud_batch.push(QuadInstance::sprite(
        [16.0, 32.0],
        [24.0, 24.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [1.0; 4],
        slot,
        0.0,
    ));

    let mut graph = RenderGraph::new();
    renderer.begin_frame();
    let reads = [minimap.id];
    let main_id = graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("main-hud", RenderTargetRef::Surface)
        },
        |cmd| {
            renderer.record(
                &mut backend,
                cmd,
                RenderTargetRef::Surface,
                (64, 64),
                cam,
                None,
                &mut hud_batch,
            );
        },
    );
    let mini_id = graph.add_node(
        ViewportNodeDesc {
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("minimap", RenderTargetRef::Offscreen(minimap.id))
        },
        |cmd| {
            renderer.record(
                &mut backend,
                cmd,
                RenderTargetRef::Offscreen(minimap.id),
                (64, 64),
                cam,
                None,
                &mut mini_batch,
            );
        },
    );
    backend.submit_graph(&mut graph).unwrap();
    assert_eq!(graph.execution_order(), &[mini_id, main_id]);
    assert_eq!(backend.last_frame().unwrap().passes.len(), 4);

    // Format rebuild + destroy must leave zero leaked handles.
    renderer
        .rebuild_for_format(&mut backend, TextureFormat::Rgba8Unorm)
        .unwrap();
    renderer.destroy(&mut backend);
    backend.destroy_render_target(minimap.id);
    assert_eq!(live_counts(&backend), base_counts);
}

/// Mandatory Constraint #1 pixel proof: render a 2D scene into an offscreen
/// `RenderTarget` AND composite it alongside a distinct 2D HUD pass onto the
/// main target inside **one** `RenderGraph` submission.
#[test]
fn single_submission_offscreen_scene_and_hud_both_survive() {
    let mut backend = WgpuBackend::new_headless().expect("headless wgpu backend");
    let minimap = backend
        .create_render_target(&rt_desc("minimap", 64, 64, true, false))
        .expect("minimap rt");
    let main_rt = backend
        .create_render_target(&rt_desc("main", 64, 64, false, true))
        .expect("main rt");
    let mut renderer =
        Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).expect("renderer2d");
    let mini_slot = renderer
        .register_texture(&mut backend, minimap.color_texture)
        .unwrap();

    let cam = CameraView {
        x: 32.0,
        y: 32.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let mut mini_batch = QuadBatch::new();
    mini_batch.push(QuadInstance::sdf(
        [32.0, 32.0],
        [64.0, 64.0],
        0.0,
        0.0,
        [0.0, 1.0, 0.0, 1.0],
        [0.0; 4],
        0.0,
    ));
    let mut composite_batch = QuadBatch::new();
    composite_batch.push(QuadInstance::sprite(
        [16.0, 32.0],
        [24.0, 48.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [1.0; 4],
        mini_slot,
        0.0,
    ));
    let mut hud_batch = QuadBatch::new();
    hud_batch.push(QuadInstance::sdf(
        [48.0, 32.0],
        [24.0, 48.0],
        0.0,
        0.0,
        [1.0, 0.0, 0.0, 1.0],
        [0.0; 4],
        0.0,
    ));

    let mut graph = RenderGraph::new();
    renderer.begin_frame();
    let reads = [minimap.id];
    graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("main-composite", RenderTargetRef::Offscreen(main_rt.id))
        },
        |cmd| {
            renderer.record(
                &mut backend,
                cmd,
                RenderTargetRef::Offscreen(main_rt.id),
                (64, 64),
                cam,
                None,
                &mut composite_batch,
            );
            renderer.record(
                &mut backend,
                cmd,
                RenderTargetRef::Offscreen(main_rt.id),
                (64, 64),
                cam,
                None,
                &mut hud_batch,
            );
        },
    );
    graph.add_node(
        ViewportNodeDesc {
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("minimap-scene", RenderTargetRef::Offscreen(minimap.id))
        },
        |cmd| {
            renderer.record(
                &mut backend,
                cmd,
                RenderTargetRef::Offscreen(minimap.id),
                (64, 64),
                cam,
                None,
                &mut mini_batch,
            );
        },
    );

    backend.submit_graph(&mut graph).expect("submit graph");
    let rgba = backend
        .read_render_target_rgba(main_rt.id)
        .expect("readback main_rt");
    let px = |x: u32, y: u32| -> &[u8] {
        let i = ((y * 64 + x) * 4) as usize;
        &rgba[i..i + 4]
    };
    let left = px(16, 32);
    let right = px(48, 32);
    assert!(
        left[1] > 200 && left[0] < 40 && left[2] < 40,
        "left half should sample green offscreen RenderTarget, got {left:?}"
    );
    assert!(
        right[0] > 200 && right[1] < 40 && right[2] < 40,
        "right half should show distinct red HUD pass, got {right:?}"
    );

    renderer.destroy(&mut backend);
    backend.destroy_render_target(main_rt.id);
    backend.destroy_render_target(minimap.id);
}
