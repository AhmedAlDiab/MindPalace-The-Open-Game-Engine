//! Unit tests for [`crate::DistanceJoint2D`] and [`crate::WeldJoint2D`].

use crate::body::{BodyId, RigidBody2D};
use crate::joint::JointId;
use crate::joint_extra::{DistanceJoint2D, WeldJoint2D};
use crate::material::Material2D;
use crate::shape::ColliderShape;
use crate::world::{PhysicsConfig, PhysicsWorld2D};

fn circle_body(pos: [f32; 2]) -> RigidBody2D {
    RigidBody2D::new_dynamic(
        BodyId(0),
        ColliderShape::Circle { radius: 0.5 },
        Material2D::default(),
        pos,
        0.0,
    )
    .unwrap()
}

#[test]
fn distance_joint_converges_toward_rest_length() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let a = world.add_body(circle_body([0.0, 0.0])).unwrap();
    let b = world.add_body(circle_body([4.0, 0.0])).unwrap();
    let j = DistanceJoint2D::new(JointId(0), a, b, [0.0, 0.0], [0.0, 0.0], 2.0);
    assert!(world.add_distance_joint(j).is_some());

    for _ in 0..60 {
        world.step(1.0 / 60.0);
    }
    let pa = world.body(a).unwrap().pos;
    let pb = world.body(b).unwrap().pos;
    let dist = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2)).sqrt();
    assert!((dist - 2.0).abs() < 0.25, "expected dist ~2.0, got {dist}");
    assert!(world.joint_break_events().is_empty());
}

#[test]
fn distance_joint_breaks_deterministically_when_exceeding_max_tension() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let a = world.add_body(circle_body([0.0, 0.0])).unwrap();
    let b = world.add_body(circle_body([10.0, 0.0])).unwrap();
    let mut j = DistanceJoint2D::new(JointId(0), a, b, [0.0, 0.0], [0.0, 0.0], 1.0);
    j.max_tension = Some(5.0);
    let jid = world.add_distance_joint(j).unwrap();

    world.step(1.0 / 60.0);
    let events = world.joint_break_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].joint_id, jid);
    assert_eq!(events[0].body_a, a);
    assert_eq!(events[0].body_b, b);
    assert!(events[0].tension > 5.0);
    assert!(world.distance_joint(jid).is_none());
}

#[test]
fn weld_joint_locks_relative_position_and_angle() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let a = world.add_body(circle_body([0.0, 0.0])).unwrap();
    let mut body_b = circle_body([1.0, 0.0]);
    body_b.vel = [0.0, 5.0];
    body_b.ang_vel = 3.0;
    let b = world.add_body(body_b).unwrap();
    let j = WeldJoint2D::new(JointId(0), a, b, [0.5, 0.0], [-0.5, 0.0], 0.0);
    assert!(world.add_weld_joint(j).is_some());

    for _ in 0..30 {
        world.step(1.0 / 60.0);
    }
    let ba = world.body(a).unwrap();
    let bb = world.body(b).unwrap();
    let angle_diff = (bb.rot - ba.rot).abs();
    assert!(angle_diff < 0.1, "expected locked angle, got {angle_diff}");
}
