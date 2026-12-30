use super::*;
use crate::body::RigidBody2D;
use crate::material::Material2D;
use crate::shape::ColliderShape;
use crate::world::PhysicsConfig;

#[test]
fn raycast_point_sweep_and_contacts_into_respect_masks_and_sort_order() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let mat = Material2D::default();
    let far = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [1.0, 1.0],
                },
                mat,
                [8.0, 0.0],
                0.0,
            )
            .unwrap()
            .with_layer(0b01),
        )
        .unwrap();
    let near = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Circle { radius: 1.0 },
                mat,
                [4.0, 0.0],
                0.0,
            )
            .unwrap()
            .with_layer(0b01),
        )
        .unwrap();
    let masked = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Circle { radius: 1.0 },
                mat,
                [2.0, 0.0],
                0.0,
            )
            .unwrap()
            .with_layer(0b10),
        )
        .unwrap();

    let mut ray_hits = [RaycastHit2D::default(); 4];
    let n = world.raycast_into([0.0, 0.0], [1.0, 0.0], 20.0, 0b01, &mut ray_hits);
    assert_eq!(n, 2);
    assert_eq!(ray_hits[0].body, near);
    assert_eq!(ray_hits[1].body, far);
    assert!(ray_hits[0].distance < ray_hits[1].distance);

    let mut pts = [BodyId(0); 4];
    let pn = world.point_into([2.0, 0.0], 0b10, &mut pts);
    assert_eq!(pn, 1);
    assert_eq!(pts[0], masked);

    let mut sweeps = [SweepHit2D::default(); 4];
    let sn = world.sweep_into([0.0, 0.0], [0.5, 0.5], [10.0, 0.0], 0b01, &mut sweeps);
    assert_eq!(sn, 2);
    assert_eq!(sweeps[0].body, near);
    assert_eq!(sweeps[1].body, far);
    assert!(sweeps[0].toi < sweeps[1].toi);

    // Dynamic overlap produces contacts_into entries with flipped normal for b.
    let dyn_b = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 1.0 },
                mat,
                [4.5, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    world.body_mut(dyn_b).unwrap().vel = [-2.0, 0.0];
    world.step(1.0 / 60.0);

    let mut ce_a = [ContactEvent2D::default(); 4];
    let mut ce_b = [ContactEvent2D::default(); 4];
    let na = world.contacts_into(near, &mut ce_a);
    let nb = world.contacts_into(dyn_b, &mut ce_b);
    assert!(na >= 1 && nb >= 1);
    assert_eq!(ce_a[0].other, dyn_b);
    assert_eq!(ce_b[0].other, near);
    assert!((ce_a[0].normal[0] + ce_b[0].normal[0]).abs() < 1e-5);
    assert!(ce_a[0].normal_impulse > 0.0);
}
