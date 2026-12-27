use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_core::{Aabb3, Bvh3, MeshBvh3, Ray3};

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: layouts and pointers are forwarded unchanged to System. The default
// alloc_zeroed and realloc both call alloc once with the full requested size.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = BYTES.try_with(|n| n.set(n.get().wrapping_add(layout.size())));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn warmed_bvh3_and_mesh_pick_allocate_nothing() {
    let mut items = Vec::with_capacity(256);
    for i in 0..256u32 {
        let x = (i % 8) as f32 * 2.0;
        let y = ((i / 8) % 8) as f32 * 2.0;
        let z = (i / 64) as f32 * 1.5;
        items.push((i, Aabb3::new([x, y, z], [x + 1.0, y + 1.0, z + 1.0])));
    }
    let query = Aabb3::new([1.0, 1.0, 0.0], [7.0, 7.0, 3.0]);
    let ray = Ray3::new([2.5, 2.5, -5.0], [0.0, 0.0, 1.0], 50.0);
    let mut bvh = Bvh3::new();
    let mut out = Vec::with_capacity(256);

    // Warm up BVH internal storage.
    bvh.rebuild(&items);
    bvh.query_aabb(&query, &items, &mut out);
    let _ = bvh.raycast(&ray, &items);

    BYTES.with(|_| {});
    let before = BYTES.get();
    let mut sink = 0u64;
    for _ in 0..200 {
        bvh.rebuild(&items);
        bvh.query_aabb(&query, &items, &mut out);
        sink = sink.wrapping_add(out.len() as u64);
        if let Some((id, _)) = bvh.raycast(&ray, &items) {
            sink = sink.wrapping_add(id as u64);
        }
    }
    assert!(sink > 0);
    assert_eq!(
        BYTES.get() - before,
        0,
        "warmed Bvh3 rebuild/query_aabb/raycast must allocate 0 bytes"
    );

    let positions = vec![
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    let indices = vec![
        0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 0, 4, 7, 0, 7, 3,
        1, 2, 6, 1, 6, 5,
    ];
    let mut mesh_bvh = MeshBvh3::new();
    mesh_bvh.rebuild(&positions, &indices);
    let pick_ray = Ray3::new([0.1, 0.2, 5.0], [0.0, 0.0, -1.0], 20.0);
    let _ = mesh_bvh.pick(&pick_ray, &positions, &indices);

    let before = BYTES.get();
    for _ in 0..200 {
        mesh_bvh.rebuild(&positions, &indices);
        if let Some(hit) = mesh_bvh.pick(&pick_ray, &positions, &indices) {
            sink = sink.wrapping_add(hit.triangle_index as u64);
        }
    }
    assert!(sink > 0);
    assert_eq!(
        BYTES.get() - before,
        0,
        "warmed MeshBvh3 rebuild/pick must allocate 0 bytes"
    );
}
