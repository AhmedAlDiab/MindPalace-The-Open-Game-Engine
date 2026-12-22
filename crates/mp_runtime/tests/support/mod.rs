//! Per-thread requested-byte counter for the motion and UI integration binaries.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn begin() -> usize {
    // Initialize the counter before enabling it. Motion checks an absolute zero.
    BYTES.set(0);
    COUNTING.set(true);
    BYTES.get()
}

pub(super) fn end() -> usize {
    let bytes = BYTES.get();
    COUNTING.set(false);
    bytes
}

fn count_allocation(bytes: usize) {
    // TLS may be unavailable during teardown; the allocator must not unwind.
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        let _ = BYTES.try_with(|n| n.set(n.get().wrapping_add(bytes)));
    }
}

struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation(layout.size());
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation(new_size);
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
