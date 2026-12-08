//! Allocation guard for reusable quad build/sort/draw-range generation.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_render_2d::{QuadBatch, QuadInstance};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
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
    let before = ALLOCATIONS.load(Ordering::Relaxed);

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
        batch.build();
        assert!(!batch.draw_ranges().is_empty());
    }

    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(before, after, "QuadBatch::build allocated on the heap");
}
