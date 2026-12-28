use mp_runtime::prelude::*;
use mp_schema::{Scene, validate_scene};

fn scene() -> Scene {
    serde_json::from_str(r#"{"name":"parents","canvas":{"width":128,"height":128},"root_entities":[{"id":1,"components":{"Transform":{"x":10,"y":20,"rot":1.5707964,"scale_x":2,"scale_y":3}}},{"id":2,"components":{"Parent":{"entity":1},"Transform":{"x":4,"y":5},"ShapeSdf":{"shape":"circle","size":[2,2]},"Collider2d":{"shape":{"Circle":{"radius":1}}}}}]}"#).unwrap()
}

#[test]
fn live_parent_reads_drive_render_collision_camera_and_keep_snapshots_local() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let t = app.world_transform(StableId(2)).unwrap();
    assert!((t.x + 5.).abs() < 0.00001 && (t.y - 28.).abs() < 0.00001);
    assert_eq!((t.scale_x, t.scale_y), (2., 3.));
    let q = app.quads();
    assert!((q[0].model_matrix[12] - t.x).abs() < 0.00001);
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(app.world());
    assert_eq!(collisions.entry(0).unwrap().center, [t.x, t.y]);
    app.camera_rig_mut()
        .set_follow(Some(CameraFollow::Entity(StableId(2))));
    app.step();
    assert_eq!((app.camera_view().x, app.camera_view().y), (t.x, t.y));
    let parent_entity = app.entity(StableId(1)).unwrap();
    app.world_mut()
        .world_mut()
        .get::<&mut Transform>(parent_entity)
        .unwrap()
        .x += 50.;
    assert!((app.world_transform(StableId(2)).unwrap().x - (t.x + 50.)).abs() < 0.00001);
    let snapshot = serde_json::to_value(app.snapshot()).unwrap();
    assert_eq!(snapshot["entities"][1]["components"]["Transform"]["x"], 4.);
    assert_eq!(snapshot["entities"][1]["components"]["Parent"]["entity"], 1);
    app.despawn(StableId(1));
    assert_eq!(app.world_transform(StableId(2)).unwrap().x, 4.);
}

#[test]
fn raw_parent_edits_cycles_missing_links_and_depth_fall_back_without_scene_size_limit() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.world_mut()
        .insert(StableId(1), Parent { entity: 2 })
        .unwrap();
    assert!(app.world_transform(StableId(2)).is_none());
    assert!(app.world_transform(StableId(1)).is_none());
    app.world_mut()
        .get::<&mut Parent>(StableId(2))
        .unwrap()
        .entity = 999;
    assert_eq!(app.world_transform(StableId(2)).unwrap().x, 4.);
    for id in 3..=1100 {
        let entity = app.spawn_with_id(StableId(id)).unwrap();
        app.world_mut()
            .world_mut()
            .insert(
                entity,
                (
                    Transform {
                        x: 1.,
                        ..Transform::default()
                    },
                    Parent { entity: id - 1 },
                ),
            )
            .unwrap();
    }
    app.world_mut().remove::<Parent>(StableId(2)).unwrap();
    assert_eq!(app.world_transform(StableId(18)).unwrap().x, 20.);
    assert!(app.world_transform(StableId(19)).is_none());
    assert!(app.world_transform(StableId(1100)).is_none());
}

#[test]
fn schema_rejects_missing_self_cycles_and_long_paths_with_assigned_ids() {
    for (parent, code) in [(2, "PARENT_SELF"), (99, "PARENT_MISSING")] {
        let mut s = scene();
        s.root_entities[1].components.parent = Some(Parent { entity: parent });
        let report = validate_scene("test", &serde_json::to_string(&s).unwrap()).unwrap_err();
        assert!(report.errors.iter().any(|e| e.code == code));
    }
    let mut s = scene();
    s.root_entities[0].id = None;
    validate_scene("test", &serde_json::to_string(&s).unwrap()).unwrap();
    s.root_entities[0].components.parent = Some(Parent { entity: 2 });
    let report = validate_scene("test", &serde_json::to_string(&s).unwrap()).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "PARENT_CYCLE"));
    s.root_entities[0].components.parent = None;
    for id in 3..=19 {
        let mut def = s.root_entities[1].clone();
        def.id = Some(id);
        def.components.parent = Some(Parent { entity: id - 1 });
        s.root_entities.push(def);
    }
    let report = validate_scene("test", &serde_json::to_string(&s).unwrap()).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "PARENT_DEPTH"));
}

#[test]
fn entity_pool_round_robin_slot_order_clear_and_empty_capacity() {
    let mut pool = EntityPool::<3>::new();
    for id in [9, 3, 6] {
        assert!(pool.register(StableId(id)));
    }
    assert!(!pool.register(StableId(9)));
    assert!(!pool.register(StableId(8)));
    assert_eq!(pool.acquire(), Some(StableId(9)));
    assert_eq!(pool.acquire(), Some(StableId(3)));
    assert!(pool.release(StableId(9)));
    assert!(!pool.release(StableId(9)));
    assert_eq!(pool.acquire(), Some(StableId(6)));
    assert_eq!(pool.acquire(), Some(StableId(9)));
    assert_eq!(pool.acquire(), None);
    assert_eq!(
        pool.iter_active().collect::<Vec<_>>(),
        vec![StableId(9), StableId(3), StableId(6)]
    );
    pool.clear();
    assert_eq!((pool.registered_count(), pool.active_count()), (3, 0));
    assert_eq!(pool.acquire(), Some(StableId(9)));
    assert_eq!(EntityPool::<0>::new().acquire(), None);
}

#[test]
fn invalid_authored_reload_is_atomic() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let before = app.canonical_state_string();
    let mut bad = scene();
    bad.root_entities[0].components.parent = Some(Parent { entity: 2 });
    assert!(app.reload_scene(bad.clone()).is_err());
    assert_eq!(app.canonical_state_string(), before);
    assert!(GameApp::from_scene(bad, 42).is_err());
}

#[test]
fn world_transform_returns_none_past_max_parent_depth() {
    let mut world = mp_ecs::MpWorld::new();
    let total = mp_schema::MAX_PARENT_DEPTH + 2;
    let mut prev = None;
    let mut last_id = StableId(0);
    for _ in 0..total {
        let (id, _) = world.spawn();
        world
            .insert(
                id,
                Transform {
                    x: 1.0,
                    ..Transform::default()
                },
            )
            .unwrap();
        if let Some(parent_id) = prev {
            world.insert(id, Parent { entity: parent_id }).unwrap();
        }
        prev = Some(id.raw());
        last_id = id;
    }
    assert!(mp_runtime::hierarchy::world_transform(&world, last_id).is_none());
}
