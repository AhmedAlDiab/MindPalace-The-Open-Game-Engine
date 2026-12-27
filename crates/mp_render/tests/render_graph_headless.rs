//! GPU-free CI tests for `RenderGraph` topological ordering, offscreen
//! composition, split-screen viewports, post-process chains, and cycle rejection.

use mp_render::{
    Color, ColorAttachmentDesc, DepthStencilAttachmentDesc, GpuBackend, HeadlessRecorderBackend,
    LoadOp, RenderGraph, RenderGraphError, RenderPassDesc, RenderTargetDesc, RenderTargetRef,
    Scissor, StoreOp, TextureDesc, TextureFormat, TextureUsage, Viewport, ViewportNodeDesc,
};

fn make_rt(
    backend: &mut HeadlessRecorderBackend,
    label: &str,
    readable: bool,
) -> mp_render::RenderTargetInfo {
    backend
        .create_render_target(&RenderTargetDesc {
            label,
            width: 64,
            height: 64,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: readable,
            copy_src: false,
        })
        .unwrap()
}

#[test]
fn minimap_mirror_and_main_reorder_topologically() {
    let mut backend = HeadlessRecorderBackend::new();
    let minimap = make_rt(&mut backend, "minimap", true);
    let mirror = make_rt(&mut backend, "mirror", true);
    let mut graph = RenderGraph::new();

    // Register main consumer BEFORE offscreen producers.
    let reads = [minimap.id, mirror.id];
    let main_id = graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("main", RenderTargetRef::Surface)
        },
        |_cmd| {},
    );
    let minimap_id = graph.add_node(
        ViewportNodeDesc {
            clear_color: Some(Color::rgb(0.0, 1.0, 0.0)),
            ..ViewportNodeDesc::new("minimap", RenderTargetRef::Offscreen(minimap.id))
        },
        |_cmd| {},
    );
    let mirror_id = graph.add_node(
        ViewportNodeDesc {
            clear_color: Some(Color::rgb(0.0, 0.0, 1.0)),
            ..ViewportNodeDesc::new("mirror", RenderTargetRef::Offscreen(mirror.id))
        },
        |_cmd| {},
    );

    backend.submit_graph(&mut graph).unwrap();
    assert_eq!(graph.execution_order(), &[minimap_id, mirror_id, main_id]);
    let frame = backend.last_frame().unwrap();
    assert_eq!(frame.passes.len(), 3);
    assert_eq!(frame.passes[0].label, "minimap");
    assert_eq!(frame.passes[1].label, "mirror");
    assert_eq!(frame.passes[2].label, "main");
}

#[test]
fn split_screen_and_two_pass_post_process_preserve_order_and_ops() {
    let mut backend = HeadlessRecorderBackend::new();
    let rt_a = make_rt(&mut backend, "post-a", true);
    let rt_b = make_rt(&mut backend, "post-b", true);
    let resolve = make_rt(&mut backend, "resolve", false);
    let depth_tex = backend
        .create_texture(&TextureDesc {
            label: "depth",
            width: 64,
            height: 64,
            format: TextureFormat::Depth24Plus,
            usage: TextureUsage::RENDER_ATTACHMENT,
            sample_count: 1,
        })
        .unwrap();
    let depth = DepthStencilAttachmentDesc {
        texture: depth_tex,
        depth_load: Some(LoadOp::Clear(1.0)),
        depth_store: Some(StoreOp::Store),
        stencil_load: None,
        stencil_store: None,
    };
    let left_vp = Viewport {
        x: 0.0,
        y: 0.0,
        width: 32.0,
        height: 64.0,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let right_sc = Scissor {
        x: 32,
        y: 0,
        width: 32,
        height: 64,
    };

    let mut graph = RenderGraph::new();
    let reads_b = [rt_b.id];
    let reads_a = [rt_a.id];
    graph.add_node(
        ViewportNodeDesc {
            reads: &reads_b,
            viewport: Some(left_vp),
            resolve_target: Some(RenderTargetRef::Offscreen(resolve.id)),
            depth_stencil: Some(depth),
            ..ViewportNodeDesc::new("split-left", RenderTargetRef::Surface)
        },
        |cmd| {
            cmd.begin_pass(RenderPassDesc {
                label: "left-pass",
                color: Some(ColorAttachmentDesc::clear(
                    RenderTargetRef::Surface,
                    Color::BLACK,
                )),
                depth_stencil: None,
            })
            .finish();
        },
    );
    graph.add_node(
        ViewportNodeDesc {
            reads: &reads_b,
            scissor: Some(right_sc),
            ..ViewportNodeDesc::new("split-right", RenderTargetRef::Surface)
        },
        |cmd| {
            cmd.begin_pass(RenderPassDesc {
                label: "right-pass",
                color: Some(ColorAttachmentDesc::load(RenderTargetRef::Surface)),
                depth_stencil: None,
            })
            .finish();
        },
    );
    graph.add_node(
        ViewportNodeDesc {
            reads: &reads_a,
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("post-b", RenderTargetRef::Offscreen(rt_b.id))
        },
        |_| {},
    );
    graph.add_node(
        ViewportNodeDesc {
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("post-a", RenderTargetRef::Offscreen(rt_a.id))
        },
        |_| {},
    );

    backend.submit_graph(&mut graph).unwrap();
    let passes = &backend.last_frame().unwrap().passes;
    assert_eq!(passes.len(), 4);
    assert_eq!(passes[0].label, "post-a");
    assert_eq!(passes[1].label, "post-b");
    assert_eq!(passes[2].label, "left-pass");
    assert_eq!(
        passes[2].resolve_target,
        Some(RenderTargetRef::Offscreen(resolve.id))
    );
    assert_eq!(passes[2].depth_stencil, Some(depth));
    assert_eq!(passes[2].viewport, Some(left_vp));
    assert_eq!(passes[3].label, "right-pass");
    assert_eq!(passes[3].scissor, Some(right_sc));
}

#[test]
fn rejects_self_dependency_and_cycles() {
    let mut backend = HeadlessRecorderBackend::new();
    let rt = make_rt(&mut backend, "loop", true);

    let mut self_graph = RenderGraph::new();
    let reads = [rt.id];
    let n0 = self_graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            ..ViewportNodeDesc::new("self-rw", RenderTargetRef::Offscreen(rt.id))
        },
        |_| {},
    );
    assert_eq!(
        self_graph.compile().unwrap_err(),
        RenderGraphError::SelfDependency(n0)
    );

    let mut explicit_self = RenderGraph::new();
    let a = explicit_self.add_node(ViewportNodeDesc::new("a", RenderTargetRef::Surface), |_| {});
    assert_eq!(
        explicit_self.depends_on(a, a),
        Err(RenderGraphError::SelfDependency(a))
    );

    let mut cycle = RenderGraph::new();
    let x = cycle.add_node(ViewportNodeDesc::new("x", RenderTargetRef::Surface), |_| {});
    let y = cycle.add_node(ViewportNodeDesc::new("y", RenderTargetRef::Surface), |_| {});
    let z = cycle.add_node(ViewportNodeDesc::new("z", RenderTargetRef::Surface), |_| {});
    cycle.depends_on(y, x).unwrap();
    cycle.depends_on(z, y).unwrap();
    cycle.depends_on(x, z).unwrap();
    assert_eq!(
        cycle.compile().unwrap_err(),
        RenderGraphError::CycleDetected
    );
}

#[test]
fn derives_raw_edges_from_resolve_and_recorded_writes_and_overrides_win() {
    let mut backend = HeadlessRecorderBackend::new();
    let rt_msaa = backend
        .create_render_target(&RenderTargetDesc {
            label: "msaa-src",
            width: 64,
            height: 64,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 4,
            readable_by_shader: false,
            copy_src: false,
        })
        .unwrap();
    let rt_resolved = make_rt(&mut backend, "resolved", true);
    let rt_recorded = make_rt(&mut backend, "recorded", true);

    let graph_vp = Viewport {
        x: 4.0,
        y: 8.0,
        width: 32.0,
        height: 24.0,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let inner_vp = Viewport {
        x: 0.0,
        y: 0.0,
        width: 64.0,
        height: 64.0,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let graph_sc = Scissor {
        x: 4,
        y: 8,
        width: 16,
        height: 16,
    };
    let inner_sc = Scissor {
        x: 0,
        y: 0,
        width: 64,
        height: 64,
    };

    let mut graph = RenderGraph::new();
    let reads = [rt_resolved.id, rt_recorded.id];
    let consumer = graph.add_node(
        ViewportNodeDesc {
            reads: &reads,
            viewport: Some(graph_vp),
            scissor: Some(graph_sc),
            ..ViewportNodeDesc::new("consumer", RenderTargetRef::Surface)
        },
        |cmd| {
            let mut p = cmd.begin_pass(RenderPassDesc {
                label: "consumer-pass",
                color: Some(ColorAttachmentDesc::clear(
                    RenderTargetRef::Surface,
                    Color::BLACK,
                )),
                depth_stencil: None,
            });
            p.set_viewport(inner_vp);
            p.set_scissor(inner_sc);
        },
    );
    let producer_resolve = graph.add_node(
        ViewportNodeDesc {
            resolve_target: Some(RenderTargetRef::Offscreen(rt_resolved.id)),
            clear_color: Some(Color::BLACK),
            ..ViewportNodeDesc::new("resolve-producer", RenderTargetRef::Offscreen(rt_msaa.id))
        },
        |_| {},
    );
    let producer_recorded = graph.add_node(
        ViewportNodeDesc::new("recorded-producer", RenderTargetRef::Surface),
        |cmd| {
            cmd.clear_target(
                "recorded-write",
                RenderTargetRef::Offscreen(rt_recorded.id),
                Color::BLACK,
            );
        },
    );

    backend.submit_graph(&mut graph).unwrap();
    let order = graph.execution_order();
    assert_eq!(order.last().copied(), Some(consumer));
    assert!(order.contains(&producer_resolve));
    assert!(order.contains(&producer_recorded));
    let passes = &backend.last_frame().unwrap().passes;
    let consumer_pass = passes.iter().find(|p| p.label == "consumer-pass").unwrap();
    assert_eq!(consumer_pass.viewport, Some(graph_vp));
    assert_eq!(consumer_pass.scissor, Some(graph_sc));
}
