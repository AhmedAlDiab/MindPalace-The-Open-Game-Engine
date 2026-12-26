//! Integration tests for `PhysicsWorld2D` stacks, friction, pin joints, wells, and determinism.

use mp_physics_2d::{
    BodyId, ColliderShape, ConvexPolygon2D, Falloff, GravityWell2D, JointId, Material2D,
    PhysicsConfig, PhysicsWorld2D, PinJoint2D, RigidBody2D, WellId,
};

fn build_demo_world() -> PhysicsWorld2D {
    let mut w = PhysicsWorld2D::new(PhysicsConfig::default());
    let mat = Material2D {
        density: 1.0,
        restitution: 0.1,
        friction: 0.6,
    };
    let floor = RigidBody2D::new_static(
        BodyId(0),
        ColliderShape::Box {
            half_extents: [20.0, 1.0],
        },
        mat,
        [0.0, -1.0],
        0.0,
    )
    .unwrap();
    w.add_body(floor).unwrap();

    for i in 0..3 {
        let b = RigidBody2D::new_dynamic(
            BodyId(0),
            ColliderShape::Box {
                half_extents: [0.5, 0.5],
            },
            mat,
            [0.0, 0.6 + i as f32 * 1.05],
            0.0,
        )
        .unwrap();
        w.add_body(b).unwrap();
    }
    let tri = ConvexPolygon2D::new(&[[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]]).unwrap();
    w.add_body(
        RigidBody2D::new_dynamic(
            BodyId(0),
            ColliderShape::ConvexPolygon(tri),
            mat,
            [4.0, 2.0],
            0.0,
        )
        .unwrap(),
    )
    .unwrap();
    w
}

#[test]
fn resting_stack_and_determinism_hold() {
    let mut a = build_demo_world();
    let mut b = build_demo_world();
    for _ in 0..180 {
        a.step(1.0 / 60.0);
        b.step(1.0 / 60.0);
    }
    assert_eq!(a.state_hash(), b.state_hash(), "bit-identical simulation");
    let bottom = a.body(BodyId(2)).unwrap();
    assert!(
        bottom.pos[1] > 0.3 && bottom.pos[1] < 0.8,
        "{:?}",
        bottom.pos
    );
    let top = a.body(BodyId(4)).unwrap();
    assert!(top.pos[1] > 2.0 && top.pos[1] < 3.0, "{:?}", top.pos);
}

#[test]
fn pin_joint_keeps_pendulum_anchored_at_fulcrum() {
    let mut w = PhysicsWorld2D::new(PhysicsConfig::default());
    let mat = Material2D::default();
    let anchor = w
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Circle { radius: 0.1 },
                mat,
                [0.0, 5.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let bob = w
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.4 },
                mat,
                [2.0, 5.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    w.add_pin_joint(PinJoint2D::new(
        JointId(0),
        anchor,
        bob,
        [0.0, 0.0],
        [-2.0, 0.0],
    ))
    .unwrap();
    for _ in 0..120 {
        w.step(1.0 / 60.0);
    }
    let b = w.body(bob).unwrap();
    let attach = b.world_point([-2.0, 0.0]);
    let dist = libm::hypotf(attach[0], attach[1] - 5.0);
    assert!(dist < 0.15, "pendulum drifted from fulcrum: {dist}");
}

#[test]
fn gravity_well_deflects_and_has_no_singularity_at_zero_distance() {
    let mut w = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..Default::default()
    });
    w.add_gravity_well(GravityWell2D::new(
        WellId(0),
        [0.0, 0.0],
        50.0,
        0.0, // clamped internally to MIN_SOFTENING_EPS
        0.0,
        Falloff::InverseSquare,
    ))
    .unwrap();
    let exact_center = w
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.5 },
                Material2D::default(),
                [0.0, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let orbiter = w
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.5 },
                Material2D::default(),
                [5.0, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    for _ in 0..60 {
        w.step(1.0 / 60.0);
    }
    let c = w.body(exact_center).unwrap();
    assert!(c.pos[0].is_finite() && c.pos[1].is_finite());
    let o = w.body(orbiter).unwrap();
    assert!(
        o.pos[0] < 4.5,
        "orbiter must accelerate toward well: {:?}",
        o.pos
    );
}

#[test]
fn locked_600_tick_world_hash_is_compiler_and_profile_invariant() {
    let mut w = build_demo_world();
    let mat = Material2D::default();
    let anchor = w
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Circle { radius: 0.1 },
                mat,
                [-4.0, 5.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let bob = w
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.4 },
                mat,
                [-2.0, 5.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    w.add_pin_joint(PinJoint2D::new(
        JointId(0),
        anchor,
        bob,
        [0.0, 0.0],
        [-2.0, 0.0],
    ))
    .unwrap();
    w.add_gravity_well(GravityWell2D::new(
        WellId(0),
        [0.0, 2.0],
        5.0,
        0.5,
        0.0,
        Falloff::InverseSquare,
    ))
    .unwrap();
    for _ in 0..600 {
        w.step(1.0 / 60.0);
    }
    let actual = format!("{:016x}", w.state_hash());
    assert_eq!(
        actual, "3eb3386135df6a62",
        "locked 600-tick mp_physics_2d world_hash diverged"
    );
}
