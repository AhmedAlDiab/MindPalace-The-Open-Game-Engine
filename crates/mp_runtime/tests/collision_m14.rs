//! Integration tests for M14.1 swept circle CCD, bounce prediction, and steering.

use mp_core::geom::{sweep_circle_aabb, sweep_circle_circle, sweep_circle_segment};
use mp_core::{Aabb2d, Circle2d, StableId};
use mp_ecs::MpWorld;
use mp_runtime::collision::CollisionWorld;
use mp_schema::{Collider2d, ColliderShape2d, Transform};

fn spawn_box(world: &mut MpWorld, id: u64, x: f32, y: f32, hw: f32, hh: f32) {
    let e = world.spawn_with_id(StableId::new(id)).unwrap();
    world
        .world_mut()
        .insert_one(
            e,
            Transform {
                x,
                y,
                ..Transform::default()
            },
        )
        .unwrap();
    world
        .world_mut()
        .insert_one(
            e,
            Collider2d::new(ColliderShape2d::Aabb {
                half_extents: [hw, hh],
            }),
        )
        .unwrap();
}

#[test]
fn sweep_circle_prevents_tunneling_and_guards_invalid_inputs() {
    let thin_wall = Aabb2d::new([50.0, -50.0], [51.0, 50.0]);
    let moving = Circle2d::new([0.0, 0.0], 5.0);
    let hit = sweep_circle_aabb(moving, [500.0, 0.0], 1.0, &thin_wall).unwrap();
    assert!((hit.center[0] - 45.0).abs() < 1e-3);
    assert!((hit.normal[0] + 1.0).abs() < 1e-4);

    // Zero velocity, negative radius, NaN.
    assert_eq!(sweep_circle_aabb(moving, [0.0, 0.0], 1.0, &thin_wall), None);
    assert_eq!(
        sweep_circle_aabb(Circle2d::new([0.0, 0.0], 0.0), [10.0, 0.0], 1.0, &thin_wall),
        None
    );
    assert_eq!(
        sweep_circle_circle(
            moving,
            [f32::NAN, 0.0],
            1.0,
            Circle2d::new([20.0, 0.0], 5.0)
        ),
        None
    );

    // Segment sweep.
    let seg_hit =
        sweep_circle_segment(moving, [100.0, 0.0], 1.0, [30.0, -20.0], [30.0, 20.0]).unwrap();
    assert!((seg_hit.center[0] - 25.0).abs() < 1e-3);
}

#[test]
fn collision_world_sweep_tie_break_and_multi_bounce() {
    let mut world = MpWorld::new();
    // Two identical walls at the exact same x=60 distance; lowest StableId (2) must win.
    spawn_box(&mut world, 5, 65.0, 0.0, 5.0, 20.0);
    spawn_box(&mut world, 2, 65.0, 0.0, 5.0, 20.0);
    // Floor at y = 60 for bank shot.
    spawn_box(&mut world, 10, 0.0, 65.0, 100.0, 5.0);

    let mut col = CollisionWorld::new();
    col.rebuild(&world);

    let hit = col
        .sweep_circle(
            Circle2d::new([0.0, 0.0], 5.0),
            [100.0, 0.0],
            2.0,
            u32::MAX,
            None,
        )
        .unwrap();
    assert_eq!(hit.entity, StableId::new(2));

    // Predict bank shot down-right hitting floor then bouncing up-right.
    let mut pts = [mp_runtime::collision::BouncePoint {
        position: [0.0, 0.0],
        normal: [0.0, 0.0],
        entity: None,
        remaining_distance: 0.0,
    }; 4];
    let count = col.predict_bounce_path(
        Circle2d::new([-20.0, 0.0], 5.0),
        [1.0, 1.0],
        150.0,
        2,
        u32::MAX,
        None,
        &mut pts,
    );
    assert!(count >= 2);
    assert_eq!(pts[0].entity, Some(StableId::new(10)));
    assert!((pts[0].normal[1] + 1.0).abs() < 1e-3);
    assert!(pts[1].position[1] < pts[0].position[1]); // bounced upward
}

#[test]
fn separation_steering_coincident_guard_and_lane_flow() {
    use mp_runtime::collision::{SeparationConfig, WaypointFlowConfig, lane_flow_steering};

    let mut world = MpWorld::new();
    // Two coincident entities at (10, 10) must yield opposite non-NaN unit pushes.
    spawn_box(&mut world, 1, 10.0, 10.0, 4.0, 4.0);
    spawn_box(&mut world, 2, 10.0, 10.0, 4.0, 4.0);
    let mut col = CollisionWorld::new();
    col.rebuild(&world);

    let cfg = SeparationConfig {
        desired_separation: 40.0,
        max_force: 100.0,
        weight: 1.0,
    };
    let f1 = col.separation_force(StableId::new(1), [10.0, 10.0], u32::MAX, cfg);
    let f2 = col.separation_force(StableId::new(2), [10.0, 10.0], u32::MAX, cfg);
    assert!(f1[0].is_finite() && f1[1].is_finite() && f2[0].is_finite() && f2[1].is_finite());
    assert!((f1[0] + f2[0]).abs() < 1e-4 && (f1[1] + f2[1]).abs() < 1e-4);
    let mag1 = (f1[0] * f1[0] + f1[1] * f1[1]).sqrt();
    assert!(mag1 > 0.1 && mag1 <= cfg.max_force + 1e-3);

    let waypoints = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
    let (steer, seg) = lane_flow_steering(
        [50.0, 30.0],
        [0.0, 0.0],
        &waypoints,
        WaypointFlowConfig::default(),
    );
    assert_eq!(seg, 0);
    assert!(steer[0] > 0.0 && steer[1] < 0.0); // forward + back toward lane center y=0
    assert_eq!(
        lane_flow_steering(
            [0.0, 0.0],
            [0.0, 0.0],
            &[[0.0, 0.0]],
            WaypointFlowConfig::default()
        ),
        ([0.0, 0.0], 0)
    );
}

#[test]
fn separation_honors_bidirectional_mask_and_raycast_matches_zero_sweep_tiebreak() {
    use mp_core::Ray2d;
    use mp_runtime::collision::{CollisionWorld, SeparationConfig};
    use mp_schema::{Collider2d, ColliderShape2d, Transform};

    let mut world = mp_ecs::MpWorld::new();
    let tr_a = Transform::default();
    let tr_b = Transform {
        x: 10.0,
        ..Transform::default()
    };
    let (id_a, _) = world.spawn();
    world.insert(id_a, tr_a).unwrap();
    world
        .insert(
            id_a,
            Collider2d {
                shape: ColliderShape2d::Circle { radius: 8.0 },
                offset: [0.0, 0.0],
                layer: 0b0001,
                mask: 0b0010,
                is_trigger: false,
            },
        )
        .unwrap();
    let (id_b, _) = world.spawn();
    world.insert(id_b, tr_b).unwrap();
    world
        .insert(
            id_b,
            Collider2d {
                shape: ColliderShape2d::Circle { radius: 8.0 },
                offset: [0.0, 0.0],
                layer: 0b0010,
                mask: 0b0100, // does NOT accept layer 0b0001
                is_trigger: false,
            },
        )
        .unwrap();
    let mut cw = CollisionWorld::new();
    cw.rebuild(&world);
    let force = cw.separation_force(id_a, [0.0, 0.0], 0b0010, SeparationConfig::default());
    assert_eq!(force, [0.0, 0.0], "neighbor mask rejects self layer");

    // Equal-t tie break favors lowest StableId for both raycast and zero-length sweep.
    let mut tie_world = mp_ecs::MpWorld::new();
    let (id_first, _) = tie_world.spawn();
    tie_world.insert(id_first, Transform::default()).unwrap();
    tie_world
        .insert(
            id_first,
            Collider2d {
                shape: ColliderShape2d::Circle { radius: 10.0 },
                offset: [0.0, 0.0],
                layer: 1,
                mask: 1,
                is_trigger: false,
            },
        )
        .unwrap();
    let (id_second, _) = tie_world.spawn();
    tie_world.insert(id_second, Transform::default()).unwrap();
    tie_world
        .insert(
            id_second,
            Collider2d {
                shape: ColliderShape2d::Circle { radius: 10.0 },
                offset: [0.0, 0.0],
                layer: 1,
                mask: 1,
                is_trigger: false,
            },
        )
        .unwrap();
    cw.rebuild(&tie_world);
    let ray_hit = cw
        .raycast(&Ray2d::new([0.0, 0.0], [1.0, 0.0], 50.0), 1)
        .unwrap();
    let sweep_hit = cw
        .sweep_circle(Circle2d::new([0.0, 0.0], 5.0), [1.0, 0.0], 0.0, 1, None)
        .unwrap();
    assert_eq!(ray_hit.entity, id_first);
    assert_eq!(sweep_hit.entity, id_first);
}
