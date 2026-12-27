//! GPU-free CI trace verifying hybrid 3D minimap + 3D main + 2D HUD pass order
//! inside a single `RenderGraph` submission on `HeadlessRecorderBackend`.

use mp_render::{
    Color, GpuBackend, HeadlessRecorderBackend, LoadOp, RenderGraph, RenderTargetDesc,
    RenderTargetRef, TextureFormat, ViewportNodeDesc,
};
use mp_render_2d::{CameraView, QuadBatch, QuadInstance, Renderer2D};
use mp_render_3d::Renderer3D;

#[test]
fn hybrid_3d_minimap_main_and_2d_hud_submit_in_exact_order() {
    let mut backend = HeadlessRecorderBackend::new();
    let minimap = backend
        .create_render_target(&RenderTargetDesc {
            label: "minimap-3d",
            width: 64,
            height: 64,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: true,
            copy_src: false,
        })
        .unwrap();
    let mut r3 = Renderer3D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let mut r2 = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let mini_slot = r2
        .register_texture(&mut backend, minimap.color_texture)
        .unwrap();

    let mut hud = QuadBatch::new();
    hud.push(QuadInstance::sprite(
        [16.0, 16.0],
        [24.0, 24.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [1.0; 4],
        mini_slot,
        0.0,
    ));
    let cam2d = CameraView {
        x: 64.0,
        y: 64.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };

    let mut graph = RenderGraph::new();
    r3.begin_frame();
    r2.begin_frame();
    let reads = [minimap.id];
    let main_id = graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            ..ViewportNodeDesc::new("main-3d-and-hud", RenderTargetRef::Surface)
        },
        |cmd| {
            r3.draw_frame(
                &mut backend,
                cmd,
                RenderTargetRef::Surface,
                128,
                128,
                LoadOp::Clear(Color::BLACK),
            );
            r2.record(
                &mut backend,
                cmd,
                RenderTargetRef::Surface,
                (128, 128),
                cam2d,
                None,
                &mut hud,
            );
        },
    );
    let mini_id = graph.add_node(
        ViewportNodeDesc::new("minimap-3d", RenderTargetRef::Offscreen(minimap.id)),
        |cmd| {
            r3.draw_frame(
                &mut backend,
                cmd,
                RenderTargetRef::Offscreen(minimap.id),
                64,
                64,
                LoadOp::Clear(Color::rgb(0.1, 0.2, 0.3)),
            );
        },
    );

    backend.submit_graph(&mut graph).unwrap();
    assert_eq!(graph.execution_order(), &[mini_id, main_id]);
    let passes = &backend.last_frame().unwrap().passes;
    assert_eq!(passes.len(), 3);
    assert_eq!(
        passes[0].target,
        Some(RenderTargetRef::Offscreen(minimap.id))
    );
    assert!(matches!(passes[0].color_load, Some(LoadOp::Clear(_))));
    assert!(passes[0].depth_stencil.is_some());
    assert_eq!(passes[0].draws.len(), 1);
    assert_eq!(passes[1].target, Some(RenderTargetRef::Surface));
    assert!(matches!(passes[1].color_load, Some(LoadOp::Clear(_))));
    assert!(passes[1].depth_stencil.is_some());
    assert_eq!(passes[1].draws.len(), 1);
    assert_eq!(passes[2].target, Some(RenderTargetRef::Surface));
    assert!(matches!(passes[2].color_load, Some(LoadOp::Load)));
    assert_eq!(passes[2].draws.len(), 1);

    r2.destroy(&mut backend);
    r3.destroy(&mut backend);
    backend.destroy_render_target(minimap.id);
}
