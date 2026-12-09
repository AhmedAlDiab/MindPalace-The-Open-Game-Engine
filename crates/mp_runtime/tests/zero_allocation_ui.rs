//! Allocation guard for the reusable UI layout engine.
//!
//! Proves that a warmed [`UiTree`] recomputes its layout with no heap
//! allocation, so the HUD can be laid out every frame on the game thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_platform::SafeAreaInsets;
use mp_runtime::UiTree;
use mp_ui::{Align, Justify, UINode, UIStyle};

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

fn hud() -> UINode {
    UINode::with_children(
        UIStyle::row()
            .with_padding([28.0, 20.0, 28.0, 20.0])
            .with_align(Align::Start)
            .with_justify(Justify::Start),
        vec![UINode::with_children(
            UIStyle::row()
                .with_padding([36.0, 24.0, 36.0, 24.0])
                .with_gap(12.0)
                .with_align(Align::Center)
                .with_justify(Justify::SpaceBetween)
                .with_grow(1.0),
            vec![
                UINode::leaf(560.0, 88.0),
                UINode::leaf(300.0, 88.0),
                UINode::leaf(120.0, 88.0),
            ],
        )],
    )
}

#[test]
fn warmed_ui_layout_does_not_allocate() {
    let mut tree = UiTree::new(hud());
    // Warm the tree, its taffy nodes and the layout rectangle vector.
    tree.update([1080.0, 2400.0], SafeAreaInsets::ZERO);
    tree.update([1080.0, 2400.0], SafeAreaInsets::new(0, 60, 0, 40));
    assert_eq!(tree.layout().len(), 5);

    // A HUD frame changes text, not geometry: the layout engine reuses its
    // cached rectangles, and a changed viewport or inset set re-runs the
    // solver (tested for correctness in `mp_ui`).
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..1_000u32 {
        tree.update([1080.0, 2400.0], SafeAreaInsets::new(0, 60, 0, 40));
    }
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(
        before, after,
        "warmed UI layout allocated on the heap (before={before}, after={after})"
    );
}
