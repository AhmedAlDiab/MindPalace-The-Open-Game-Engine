use mp_schema::{Collider2d, ColliderShape2d, Transform};

use super::Physics2dBridge;
use crate::GameApp;

fn empty_scene() -> mp_schema::Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "physics_bridge",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": []
        }"#,
    )
    .unwrap()
}

#[test]
fn syncs_colliders_and_writes_back_dynamic_transforms() {
    let mut app = GameApp::from_scene(empty_scene(), 7).unwrap();

    let (floor, _) = app.spawn();
    app.set_component(
        floor,
        Transform {
            x: 0.0,
            y: 200.0,
            ..Default::default()
        },
    );
    app.set_component(
        floor,
        Collider2d {
            shape: ColliderShape2d::Aabb {
                half_extents: [100.0, 10.0],
            },
            is_trigger: false,
            ..Default::default()
        },
    );

    let (box_id, _) = app.spawn();
    app.set_component(
        box_id,
        Transform {
            x: 10.0,
            y: 0.0,
            ..Default::default()
        },
    );
    app.set_component(
        box_id,
        Collider2d {
            shape: ColliderShape2d::Aabb {
                half_extents: [8.0, 8.0],
            },
            is_trigger: false,
            ..Default::default()
        },
    );

    let mut bridge: Physics2dBridge<u32> = Physics2dBridge::new();
    let mut next_body = 10u32;
    let added = bridge.sync_scene_colliders(&app, |_desc| {
        let b = next_body;
        next_body += 1;
        Some(b)
    });
    assert_eq!(added, 2);
    assert_eq!(bridge.sync_scene_colliders(&app, |_| Some(999)), 0);
    assert_eq!(bridge.body_for(floor), Some(10));
    assert_eq!(bridge.entity_for(11), Some(box_id));

    let updated = bridge.write_back_transforms(&mut app, |b| match b {
        11 => Some(([10.0, 42.5], 0.25)),
        _ => None,
    });
    assert_eq!(updated, 1);
    let pos = app
        .with_component::<Transform, _>(box_id, |t| (t.x, t.y, t.rot))
        .unwrap();
    assert_eq!(pos, (10.0, 42.5, 0.25));
}
