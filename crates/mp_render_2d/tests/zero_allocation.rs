//! Allocation guard for reusable quad build/sort/draw-range generation.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_render_2d::{QuadBatch, QuadInstance};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
}

struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn quad_batch_build_does_not_allocate_after_warmup() {
    const QUADS: usize = 2_000;
    let mut batch = QuadBatch::with_capacity(QUADS);
    for index in 0..QUADS {
        batch.push(QuadInstance::sprite(
            [index as f32, 0.0],
            [16.0, 16.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
            (index % 3) as u32,
            (index % 17) as f32,
        ));
    }
    batch.build();
    let _ = batch.draw_ranges();
    // Warm the M7 SDF-extension capacity too (ring/arc/shadow per frame).
    batch.push(QuadInstance::ring([0.0, 0.0], 40.0, 28.0, [1.0; 4], 3.0));
    batch.push(QuadInstance::arc(
        [0.0, 0.0],
        40.0,
        28.0,
        0.0,
        1.5,
        [1.0; 4],
        3.0,
    ));
    batch.push(QuadInstance::sdf_shadowed(
        [0.0, 0.0],
        [30.0, 20.0],
        0.0,
        8.0,
        [1.0; 4],
        [0.0, 0.0, 0.0, 0.5],
        2.0,
        6.0,
        [3.0, 4.0],
        0.6,
        3.0,
    ));
    batch.build();
    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();

    for frame in 0..100 {
        batch.clear();
        for index in 0..QUADS {
            batch.push(QuadInstance::sprite(
                [index as f32, frame as f32],
                [16.0, 16.0],
                0.0,
                [0.0, 0.0, 1.0, 1.0],
                [1.0; 4],
                (index % 3) as u32,
                (index % 17) as f32,
            ));
        }
        // M7 SDF extensions share the same zero-alloc batch path.
        batch.push(QuadInstance::ring([0.0, 0.0], 40.0, 28.0, [1.0; 4], 3.0));
        batch.push(QuadInstance::arc(
            [0.0, 0.0],
            40.0,
            28.0,
            0.0,
            1.5,
            [1.0; 4],
            3.0,
        ));
        batch.push(QuadInstance::sdf_shadowed(
            [0.0, 0.0],
            [30.0, 20.0],
            0.0,
            8.0,
            [1.0; 4],
            [0.0, 0.0, 0.0, 0.5],
            2.0,
            6.0,
            [3.0, 4.0],
            0.6,
            3.0,
        ));
        batch.build();
        assert!(!batch.draw_ranges().is_empty());
    }

    let after = ALLOCATIONS.get();
    assert_eq!(before, after, "QuadBatch::build allocated on the heap");
}

#[test]
fn polygon_ribbon_and_plotter_do_not_allocate_after_warmup() {
    use mp_render_2d::{
        ArrowStyle, PlotStyle, PolygonBatch, RibbonStyle, plot_radar, plot_sparkline,
        plot_waveform, push_dashed_arc, push_polyline, push_telegraph_arrow, push_trail,
    };

    let mut batch = PolygonBatch::with_capacity(2048, 4096);
    let poly = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 20.0],
        [20.0, 20.0],
        [20.0, 40.0],
        [0.0, 40.0],
    ];
    let pts = [[0.0, 0.0], [20.0, 10.0], [40.0, 0.0], [60.0, 10.0]];
    let samples = [0.2, 0.8, 0.4, 0.9, 0.1, 0.6];
    let style = PlotStyle::default();
    let rib = RibbonStyle {
        width: 3.0,
        color: [1.0; 4],
    };
    let arrow = ArrowStyle {
        width: 3.0,
        head_length: 10.0,
        head_width: 12.0,
        color: [1.0; 4],
    };

    // Warm only the polygon; the first ribbon and plot calls are measured.
    batch.push_polygon(&poly, [1.0; 4]);
    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for _ in 0..100 {
        batch.clear();
        batch.push_polygon(&poly, [1.0; 4]);
        push_polyline(&mut batch, &pts, rib);
        push_trail(&mut batch, &pts, 6.0, 1.0, [1.0; 4], [0.0; 4]);
        push_telegraph_arrow(&mut batch, [0.0, 0.0], [50.0, 25.0], arrow);
        push_dashed_arc(
            &mut batch,
            [0.0, 0.0],
            30.0,
            0.0,
            core::f32::consts::PI,
            6,
            3.0,
            [1.0; 4],
        );
        plot_sparkline(&mut batch, [0.0, 0.0, 80.0, 30.0], &samples, style);
        plot_waveform(&mut batch, [0.0, 0.0, 80.0, 30.0], &samples, style);
        plot_radar(&mut batch, [40.0, 40.0], 25.0, &samples, style);
        std::hint::black_box(batch.indices().len());
    }
    let after = ALLOCATIONS.get();
    assert_eq!(
        before, after,
        "polygon/ribbon/plotter allocated on the heap"
    );
}

#[test]
fn renderer_2d_and_polygon_command_recording_do_not_allocate_after_warmup() {
    use mp_render::{CommandList, HeadlessRecorderBackend, RenderTargetRef, TextureFormat};
    use mp_render_2d::{CameraView, PolygonBatch, PolygonPipeline, Renderer2D};

    let mut backend = HeadlessRecorderBackend::new();
    backend.set_recording(false);
    let mut r2d = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let mut poly = PolygonPipeline::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let mut qbatch = QuadBatch::with_capacity(64);
    let mut pbatch = PolygonBatch::with_capacity(64, 128);
    let mut cmd = CommandList::with_capacity(16 * 1024, 16, 8, 64);

    for i in 0..8 {
        qbatch.push(QuadInstance::sprite(
            [i as f32 * 8.0, 0.0],
            [8.0, 8.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
            0,
            0.0,
        ));
    }
    pbatch.push_convex_fan(
        &[[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]],
        [1.0; 4],
    );
    let cam = CameraView::default();

    // Warm up upload staging, instance buffer, viewport rings, and draw ranges.
    for _ in 0..4 {
        r2d.begin_frame();
        poly.begin_frame();
        cmd.reset();
        r2d.record_scissored_at(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            (128, 128),
            cam,
            None,
            &mut qbatch,
            None,
            0,
        );
        poly.record(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            (128, 128),
            cam,
            None,
            &pbatch,
        );
    }

    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for _ in 0..100 {
        r2d.begin_frame();
        poly.begin_frame();
        cmd.reset();
        r2d.record_scissored_at(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            (128, 128),
            cam,
            None,
            &mut qbatch,
            None,
            0,
        );
        poly.record(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            (128, 128),
            cam,
            None,
            &pbatch,
        );
        std::hint::black_box(cmd.passes().len());
    }
    let after = ALLOCATIONS.get();
    assert_eq!(
        before, after,
        "Renderer2D / PolygonPipeline command recording allocated on the heap"
    );
}
