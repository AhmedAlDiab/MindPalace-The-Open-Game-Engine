//! Allocation guard for the collision broadphase and every query.
//!
//! `CollisionWorld::new` allocates its fixed buffers once; after that
//! `rebuild`, `overlap_pairs`, `query_*` and `raycast` must stay at zero heap
//! bytes across hundreds of cycles.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_core::{Aabb2d, Circle2d, Ray2d, StableId};
use mp_ecs::MpWorld;
use mp_runtime::collision::{CollisionWorld, OverlapPair};
use mp_schema::{Collider2d, ColliderShape2d, Transform};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set only by the thread that is measuring, so allocations from the
    /// libtest output thread can never enter a measurement window.
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn counting() -> bool {
    COUNTING.try_with(|flag| flag.get()).unwrap_or(false)
}

fn begin() -> usize {
    COUNTING.with(|flag| flag.set(true));
    ALLOCATIONS.load(Ordering::Relaxed)
}

fn end() -> usize {
    COUNTING.with(|flag| flag.set(false));
    ALLOCATIONS.load(Ordering::Relaxed)
}

struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counting() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// 256 colliders spread over the grid, mixing boxes, circles and one oversize.
fn scene_world() -> MpWorld {
    let mut world = MpWorld::new();
    let mut rng = mp_core::DeterministicRng::new(0x5EED_C011);
    for id in 1..=256u64 {
        let entity = world.spawn_with_id(StableId::new(id)).unwrap();
        let x = rng.next_below(2400) as f32 - 1200.0;
        let y = rng.next_below(2400) as f32 - 1200.0;
        let transform = Transform {
            x,
            y,
            ..Transform::default()
        };
        world.world_mut().insert_one(entity, transform).unwrap();
        let shape = if id % 4 == 0 {
            ColliderShape2d::Aabb {
                half_extents: [2200.0, 2200.0],
            }
        } else if id % 2 == 0 {
            ColliderShape2d::Circle { radius: 12.0 }
        } else {
            ColliderShape2d::Aabb {
                half_extents: [18.0, 26.0],
            }
        };
        world
            .world_mut()
            .insert_one(entity, Collider2d::new(shape))
            .unwrap();
    }
    world
}

#[test]
fn collision_queries_do_not_allocate() {
    let world = scene_world();
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);

    // Output buffers are sized during warm-up; the measured window must not
    // grow them.
    let mut ids: Vec<StableId> = Vec::with_capacity(1024);
    let mut pairs: Vec<OverlapPair> = Vec::with_capacity(4096);
    let probe = Aabb2d::new([-600.0, -600.0], [600.0, 600.0]);
    let circle = Circle2d::new([0.0, 0.0], 400.0);
    let ray = Ray2d::new([-1400.0, 0.0], [1.0, 0.0], 3000.0);
    collisions.overlap_pairs(&mut pairs);
    assert!(!pairs.is_empty(), "the fixture must produce overlaps");

    let before = begin();
    for _ in 0..500 {
        collisions.rebuild(&world);
        collisions.query_point([0.0, 0.0], u32::MAX, &mut ids);
        collisions.query_aabb(&probe, u32::MAX, &mut ids);
        collisions.query_circle(&circle, u32::MAX, &mut ids);
        collisions.overlap_pairs(&mut pairs);
        let _ = collisions.raycast(&ray, u32::MAX);
    }
    let after = end();
    assert_eq!(before, after, "collision hot loop allocated on the heap");
}

#[test]
fn m14_geometry_ccd_and_steering_do_not_allocate() {
    use mp_core::geom::{ArcLengthTable, slice_polygon_halfplane, triangulate_ear_clip};
    use mp_runtime::collision::{
        BouncePoint, SeparationConfig, WaypointFlowConfig, lane_flow_steering,
    };

    let world = scene_world();
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);

    let poly = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let mut sliced = [[0.0; 2]; 8];
    let mut work = [0usize; 4];
    let mut tris = [[0usize; 3]; 2];
    let bez = ArcLengthTable::<17>::build_cubic_bezier(
        [0.0, 0.0],
        [5.0, 10.0],
        [15.0, 10.0],
        [20.0, 0.0],
    );
    let mut bounces = [BouncePoint {
        position: [0.0, 0.0],
        normal: [0.0, 0.0],
        entity: None,
        remaining_distance: 0.0,
    }; 4];
    let waypoints = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
    let sep_cfg = SeparationConfig::default();
    let flow_cfg = WaypointFlowConfig::default();
    let moving = Circle2d::new([-100.0, 0.0], 8.0);

    let before = begin();
    for _ in 0..200 {
        std::hint::black_box(slice_polygon_halfplane(
            &poly,
            [5.0, 0.0],
            [1.0, 0.0],
            &mut sliced,
        ));
        std::hint::black_box(triangulate_ear_clip(&poly, &mut work, &mut tris));
        std::hint::black_box(bez.sample_distance(5.0));
        std::hint::black_box(collisions.sweep_circle(moving, [1.0, 0.0], 500.0, u32::MAX, None));
        std::hint::black_box(collisions.predict_bounce_path(
            moving,
            [1.0, 0.5],
            500.0,
            2,
            u32::MAX,
            None,
            &mut bounces,
        ));
        std::hint::black_box(collisions.separation_force(
            StableId::new(1),
            [0.0, 0.0],
            u32::MAX,
            sep_cfg,
        ));
        std::hint::black_box(lane_flow_steering(
            [20.0, 10.0],
            [10.0, 0.0],
            &waypoints,
            flow_cfg,
        ));
    }
    let after = end();
    assert_eq!(before, after, "M14.1 hot path allocated on the heap");
}
