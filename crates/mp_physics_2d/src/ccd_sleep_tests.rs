use crate::body::{BodyId, RigidBody2D};
use crate::material::Material2D;
use crate::shape::ColliderShape;
use crate::world::{PhysicsConfig, PhysicsWorld2D};

#[test]
fn ccd_stops_fast_body_before_tunneling_thin_wall() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let mat = Material2D::default();
    // Thin vertical wall centered at x = 5.0 (x in [4.9, 5.1]).
    world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [0.1, 10.0],
                },
                mat,
                [5.0, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let bullet = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.25 },
                mat,
                [0.0, 0.0],
                0.0,
            )
            .unwrap()
            .with_ccd(true),
        )
        .unwrap();
    // Moves 20 units in a single tick at dt = 1/60 -> would jump cleanly past x = 5.0.
    world.body_mut(bullet).unwrap().vel = [1200.0, 0.0];
    world.step(1.0 / 60.0);

    let after = world.body(bullet).unwrap();
    assert!(
        after.pos[0] < 4.9,
        "CCD body tunneled through thin wall: pos={:?}",
        after.pos
    );
    assert!(after.vel[0] <= 0.0, "inward velocity must be stopped");
}

#[test]
fn deterministic_sleeping_puts_calm_body_to_sleep_and_wakes_on_impulse() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        sleep_enabled: true,
        sleep_linear_threshold: 0.5,
        sleep_angular_threshold: 0.1,
        sleep_ticks_threshold: 3,
        ..PhysicsConfig::default()
    });
    let mat = Material2D::default();
    let id = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.5 },
                mat,
                [0.0, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    world.body_mut(id).unwrap().vel = [0.1, 0.0];

    world.step(1.0 / 60.0);
    world.step(1.0 / 60.0);
    assert!(!world.body(id).unwrap().sleeping);
    world.step(1.0 / 60.0);
    assert!(world.body(id).unwrap().sleeping);
    assert_eq!(world.body(id).unwrap().vel, [0.0, 0.0]);

    // Applying impulse wakes the body immediately.
    world
        .body_mut(id)
        .unwrap()
        .apply_impulse_at([5.0, 0.0], [0.0, 0.0]);
    assert!(!world.body(id).unwrap().sleeping);
    assert_eq!(world.body(id).unwrap().sleep_ticks, 0);
}
