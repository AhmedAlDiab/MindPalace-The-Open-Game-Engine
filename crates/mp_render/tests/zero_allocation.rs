//! Zero-allocation guard for warmed `CommandList` recording.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_render::{
    BufferDesc, BufferUsage, Color, ColorAttachmentDesc, CommandList, GpuBackend,
    HeadlessRecorderBackend, LoadOp, RenderPassDesc, RenderTargetRef, StoreOp,
};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
}

struct CountingAllocator;

// SAFETY: delegates directly to System with unchanged layouts and pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        // SAFETY: forwarded under the original contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        // SAFETY: forwarded under the original contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn command_list_reset_and_record_allocate_zero_bytes_after_warmup() {
    let mut backend = HeadlessRecorderBackend::new();
    let buf = backend
        .create_buffer(&BufferDesc {
            label: "u",
            size: 1024,
            usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        })
        .unwrap();
    let payload = [7_u8; 64];
    let mut cmd = CommandList::with_capacity(4096, 16, 8, 64);

    // Warm up.
    for _ in 0..4 {
        cmd.reset();
        cmd.upload_buffer(buf, 0, &payload);
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "warm",
            color: Some(ColorAttachmentDesc {
                target: RenderTargetRef::Surface,
                resolve_target: None,
                load: LoadOp::Clear(Color::BLACK),
                store: StoreOp::Store,
            }),
            depth_stencil: None,
        });
        pass.draw(0..6, 0..10);
        pass.finish();
    }

    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for frame in 0..1_000 {
        cmd.reset();
        cmd.upload_buffer(buf, ((frame % 8) * 64) as u64, &payload);
        cmd.clear_target("clear", RenderTargetRef::Surface, Color::BLACK);
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "draw",
            color: Some(ColorAttachmentDesc::load(RenderTargetRef::Surface)),
            depth_stencil: None,
        });
        pass.draw(0..6, 0..10);
        pass.draw_indexed(0..12, 0, 0..1);
        pass.finish();
        std::hint::black_box(cmd.passes().len());
    }
    let after = ALLOCATIONS.get();
    assert_eq!(after - before, 0, "CommandList allocated on the heap");
}

#[test]
fn render_graph_reset_add_and_compile_allocate_zero_bytes_after_warmup() {
    use mp_render::{RenderGraph, RenderTargetDesc, TextureFormat, ViewportNodeDesc};

    let mut backend = HeadlessRecorderBackend::new();
    let rt_a = backend
        .create_render_target(&RenderTargetDesc {
            label: "rt-a",
            width: 32,
            height: 32,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: true,
            copy_src: false,
        })
        .unwrap();
    let rt_b = backend
        .create_render_target(&RenderTargetDesc {
            label: "rt-b",
            width: 32,
            height: 32,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: true,
            copy_src: false,
        })
        .unwrap();
    let reads_a = [rt_a.id];
    let reads_b = [rt_b.id];
    let mut graph = RenderGraph::with_capacity(4);

    // Warm up.
    for _ in 0..4 {
        graph.reset();
        let n_main = graph.add_node(
            ViewportNodeDesc {
                reads: &reads_b,
                ..ViewportNodeDesc::new("main", RenderTargetRef::Surface)
            },
            |cmd| cmd.clear_target("main-clear", RenderTargetRef::Surface, Color::BLACK),
        );
        let n_post = graph.add_node(
            ViewportNodeDesc {
                reads: &reads_a,
                ..ViewportNodeDesc::new("post", RenderTargetRef::Offscreen(rt_b.id))
            },
            |cmd| {
                cmd.clear_target(
                    "post-clear",
                    RenderTargetRef::Offscreen(rt_b.id),
                    Color::BLACK,
                )
            },
        );
        let n_scene = graph.add_node(
            ViewportNodeDesc::new("scene", RenderTargetRef::Offscreen(rt_a.id)),
            |cmd| {
                cmd.clear_target(
                    "scene-clear",
                    RenderTargetRef::Offscreen(rt_a.id),
                    Color::BLACK,
                )
            },
        );
        graph.depends_on(n_main, n_post).unwrap();
        graph.depends_on(n_post, n_scene).unwrap();
        let _ = graph.compile().unwrap();
    }

    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for _ in 0..500 {
        graph.reset();
        let n_main = graph.add_node(
            ViewportNodeDesc {
                reads: &reads_b,
                ..ViewportNodeDesc::new("main", RenderTargetRef::Surface)
            },
            |cmd| cmd.clear_target("main-clear", RenderTargetRef::Surface, Color::BLACK),
        );
        let n_post = graph.add_node(
            ViewportNodeDesc {
                reads: &reads_a,
                ..ViewportNodeDesc::new("post", RenderTargetRef::Offscreen(rt_b.id))
            },
            |cmd| {
                cmd.clear_target(
                    "post-clear",
                    RenderTargetRef::Offscreen(rt_b.id),
                    Color::BLACK,
                )
            },
        );
        let n_scene = graph.add_node(
            ViewportNodeDesc::new("scene", RenderTargetRef::Offscreen(rt_a.id)),
            |cmd| {
                cmd.clear_target(
                    "scene-clear",
                    RenderTargetRef::Offscreen(rt_a.id),
                    Color::BLACK,
                )
            },
        );
        graph.depends_on(n_main, n_post).unwrap();
        graph.depends_on(n_post, n_scene).unwrap();
        std::hint::black_box(graph.compile().unwrap().passes().len());
    }
    let after = ALLOCATIONS.get();
    assert_eq!(after - before, 0, "RenderGraph allocated on the heap");
}
