//! 12th release zero-allocation suite: `PhysicsWorld2D::step` allocates 0 bytes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_physics_2d::{
    BodyId, ColliderShape, CombineRule, ContactEvent2D, ConvexPolygon2D, Falloff, GravityWell2D,
    JointId, Material2D, PhysicsConfig, PhysicsWorld2D, PinJoint2D, RaycastHit2D, RigidBody2D,
    SharedMaterial, SweepHit2D, WellId,
};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
}

struct CountingAllocator;

// SAFETY: forwards every call verbatim to System and only counts allocations.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn warmed_physics_world_step_does_not_allocate() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        sleep_enabled: true,
        ..PhysicsConfig::default()
    });
    let mat = Material2D::default();
    let shared = world
        .add_material(SharedMaterial {
            material: mat,
            friction_combine: CombineRule::Average,
            restitution_combine: CombineRule::Max,
        })
        .unwrap();
    let anchor = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [20.0, 1.0],
                },
                mat,
                [0.0, -1.0],
                0.0,
            )
            .unwrap()
            .with_material_id(shared),
        )
        .unwrap();
    let b1 = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.6 },
                mat,
                [0.0, 1.0],
                0.0,
            )
            .unwrap()
            .with_material_id(shared)
            .with_ccd(true),
        )
        .unwrap();
    let poly = ConvexPolygon2D::new(&[[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]]).unwrap();
    world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::ConvexPolygon(poly),
                mat,
                [0.4, 2.2],
                0.2,
            )
            .unwrap(),
        )
        .unwrap();
    world
        .add_pin_joint(PinJoint2D::new(
            JointId(0),
            anchor,
            b1,
            [2.0, 4.0],
            [-1.0, 0.0],
        ))
        .unwrap();
    world
        .add_gravity_well(GravityWell2D::new(
            WellId(0),
            [0.0, 2.0],
            8.0,
            0.1,
            10.0,
            Falloff::InverseSquare,
        ))
        .unwrap();

    // Add a dense overlapping cluster (> 64 contacts) to exercise contact sorting with 0 allocs.
    for i in 0..20u32 {
        let row = (i / 5) as f32 * 0.1;
        let col = (i % 5) as f32 * 0.1;
        world
            .add_body(
                RigidBody2D::new_dynamic(
                    BodyId(0),
                    ColliderShape::Circle { radius: 4.0 },
                    mat,
                    [col, row],
                    0.0,
                )
                .unwrap(),
            )
            .unwrap();
    }

    // Add a sensor volume to exercise trigger_events() inside the 0-alloc loop.
    world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [3.0, 3.0],
                },
                mat,
                [0.0, 0.5],
                0.0,
            )
            .unwrap()
            .with_sensor(true),
        )
        .unwrap();

    // Warm up before measuring.
    world.step(1.0 / 60.0);
    assert!(
        world.contacts().len() > 64,
        "expected dense contact set (> 64), got {}",
        world.contacts().len()
    );
    let mut ray_buf = [RaycastHit2D::default(); 8];
    let mut pt_buf = [BodyId(0); 8];
    let mut sweep_buf = [SweepHit2D::default(); 8];
    let mut contact_buf = [ContactEvent2D::default(); 8];
    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for _ in 0..300 {
        world.step(1.0 / 60.0);
        let _ = world.trigger_events().len();
        let _ = world.raycast_into([-5.0, 0.0], [1.0, 0.0], 15.0, u32::MAX, &mut ray_buf);
        let _ = world.point_into([0.0, 0.0], u32::MAX, &mut pt_buf);
        let _ = world.sweep_into(
            [-5.0, 0.0],
            [0.5, 0.5],
            [10.0, 0.0],
            u32::MAX,
            &mut sweep_buf,
        );
        let _ = world.contacts_into(b1, &mut contact_buf);
    }
    let after = ALLOCATIONS.get();
    assert_eq!(
        after, before,
        "PhysicsWorld2D::step and _into queries allocated on the heap"
    );
    assert!(world.state_hash() != 0);
}
