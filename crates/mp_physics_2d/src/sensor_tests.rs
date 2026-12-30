use super::*;
use crate::body::RigidBody2D;
use crate::material::Material2D;
use crate::shape::ColliderShape;
use crate::world::{PhysicsConfig, PhysicsWorld2D};

#[test]
fn sensor_emits_enter_stay_exit_without_physical_resolution() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let mat = Material2D::default();
    let sensor = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [1.0, 1.0],
                },
                mat,
                [0.0, 0.0],
                0.0,
            )
            .unwrap()
            .with_sensor(true),
        )
        .unwrap();
    let ball = world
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
    world.body_mut(ball).unwrap().vel = [60.0, 0.0];

    world.step(1.0 / 60.0);
    assert_eq!(
        world.trigger_events(),
        &[TriggerEvent {
            kind: TriggerEventKind::Enter,
            sensor,
            other: ball,
        }]
    );
    assert!(world.contacts().is_empty());
    // Velocity unaffected by sensor overlap.
    assert!((world.body(ball).unwrap().vel[0] - 60.0).abs() < 1e-4);

    world.step(1.0 / 60.0);
    assert_eq!(
        world.trigger_events(),
        &[TriggerEvent {
            kind: TriggerEventKind::Stay,
            sensor,
            other: ball,
        }]
    );

    // Move ball far outside sensor.
    world.body_mut(ball).unwrap().pos = [10.0, 0.0];
    world.step(1.0 / 60.0);
    assert_eq!(
        world.trigger_events(),
        &[TriggerEvent {
            kind: TriggerEventKind::Exit,
            sensor,
            other: ball,
        }]
    );
}
