use super::*;

#[test]
fn snapshot_presence_counts_once_in_stable_id_order() {
    let expected: Snapshot = serde_json::from_value(json!({
        "tick": 0, "time_seconds": 0.0, "state_hash": "x",
        "entities": [
            {"id": 9, "name": "shared", "components": {"A": {"x": 1}}},
            {"id": 2, "name": "gone", "components": {"A": {}, "B": {}}}
        ]
    }))
    .unwrap();
    let mut actual = expected.clone();
    actual.entities[1].id = 5;
    actual.entities[0]
        .components
        .insert("A".into(), json!({"x": 2}));
    for (left, right, present) in [(&expected, &actual, true), (&actual, &expected, false)] {
        let diff = diff_snapshots(left, right);
        assert_eq!(diff.total, 3);
        let first = diff.first.unwrap();
        assert_eq!(first.entity_id, 2);
        assert_eq!(first.field, "present");
        assert_eq!(first.expected, present);
        assert_eq!(first.actual, !present);
    }
}

fn diff_fixture(rows: &[(u64, i32)]) -> Snapshot {
    let entities: Vec<_> = rows
        .iter()
        .map(|&(id, x)| {
            json!({"id": id, "name": format!("e{id}"), "components": {"A": {"x": x}, "B": {}}})
        })
        .collect();
    serde_json::from_value(json!({
        "tick": 0, "time_seconds": 0.0, "state_hash": "x", "entities": entities
    }))
    .unwrap()
}

#[test]
fn ordered_and_shuffled_snapshots_merge_identically() {
    // The first record for ID 2 wins, even when duplicates are separated.
    let left = diff_fixture(&[(1, 0), (2, 1), (2, 99), (3, 0), (6, 0), (8, 0), (10, 0)]);
    let right = diff_fixture(&[(1, 0), (2, 2), (4, 0), (6, 0), (7, 0)]);
    let mut shuffled_left = left.clone();
    shuffled_left.entities.swap(0, 2);
    shuffled_left.entities.swap(0, 6);
    let mut shuffled_right = right.clone();
    shuffled_right.entities.reverse();

    for expected in [&left, &shuffled_left] {
        for actual in [&right, &shuffled_right] {
            for (a, b, from, to) in [(expected, actual, 1, 2), (actual, expected, 2, 1)] {
                let diff = diff_snapshots(a, b);
                // One field change, plus presence changes for 3, 4, 7, 8 and 10.
                assert_eq!(diff.total, 6);
                let first = diff.first.unwrap();
                assert_eq!(first.entity_id, 2);
                assert_eq!(first.name.as_deref(), Some("e2"));
                assert_eq!(first.component, "A");
                assert_eq!(first.field, "x");
                assert_eq!(first.expected, from);
                assert_eq!(first.actual, to);
            }

            // Only the first detail is retained. Expose each successive change
            // by removing the preceding ID, leaving unchanged ID 6 in the merge.
            let mut a = expected.clone();
            let mut b = actual.clone();
            for (previous, id, removed, remaining) in [
                (2, 3, true, 5),
                (3, 4, false, 4),
                (4, 7, false, 3),
                (7, 8, true, 2),
                (8, 10, true, 1),
            ] {
                a.entities.retain(|entity| entity.id != previous);
                b.entities.retain(|entity| entity.id != previous);
                let diff = diff_snapshots(&a, &b);
                assert_eq!(diff.total, remaining);
                let first = diff.first.unwrap();
                assert_eq!(first.entity_id, id);
                assert_eq!(first.component, "<entity>");
                assert_eq!(first.field, "present");
                assert_eq!(first.expected, removed);
                assert_eq!(first.actual, !removed);
            }
            a.entities.retain(|entity| entity.id != 10);
            let unchanged = diff_snapshots(&a, &b);
            assert_eq!(unchanged.total, 0);
            assert!(unchanged.first.is_none());
        }
    }
}

#[test]
fn snapshot_merge_handles_empty_inputs_and_component_tails() {
    let empty = diff_fixture(&[]);
    let unchanged = diff_snapshots(&empty, &empty);
    assert_eq!(unchanged.total, 0);
    assert!(unchanged.first.is_none());
    for rows in [[(1, 0), (3, 0)], [(3, 0), (1, 0)]] {
        let full = diff_fixture(&rows);
        for (a, b, present) in [(&empty, &full, false), (&full, &empty, true)] {
            let diff = diff_snapshots(a, b);
            assert_eq!(diff.total, 2);
            let first = diff.first.unwrap();
            assert_eq!(first.entity_id, 1);
            assert_eq!(first.field, "present");
            assert_eq!(first.expected, present);
            assert_eq!(first.actual, !present);
        }
        let mut changed = full.clone();
        let components = &mut changed.entities[0].components;
        components.remove("B");
        components.insert("C".into(), json!(42));
        let diff = diff_snapshots(&full, &changed);
        assert_eq!(diff.total, 2);
        let first = diff.first.unwrap();
        assert_eq!(first.component, "B");
        assert_eq!(first.expected, json!({}));
        assert_eq!(first.actual, Value::Null);
    }
}

fn observe_clicks(app: &mut GameApp) {
    let count = app.ui_events().len();
    let id = app.entity(mp_core::StableId(1)).unwrap();
    app.world()
        .world()
        .get::<&mut mp_schema::Transform>(id)
        .unwrap()
        .x += count as f32;
    assert!(
        app.touch_events().is_empty(),
        "UI input must not leak to gameplay"
    );
}

#[test]
fn ui_replay_delivers_clicks_to_fixed_systems() {
    let scene = serde_json::from_str(
        r#"{
        "version":1,"name":"ui-replay","canvas":{"width":200,"height":200},
        "root_entities":[{"id":1,"components":{"Transform":{"x":0,"y":0}}}],
        "ui":{"root":{"type":"button","label":"OK","width":100,"height":50}}
    }"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.add_fixed_system(mp_runtime::FixedStage::Update, observe_clicks);
    let script = serde_json::from_str(
        r#"{"events":[
        {"tick":1,"phase":"down","x":20,"y":20},
        {"tick":1,"phase":"up","x":20,"y":20}
    ]}"#,
    )
    .unwrap();
    run_replay(&mut app, Some(script), 2);
    let id = app.entity(mp_core::StableId(1)).unwrap();
    assert_eq!(
        app.world()
            .world()
            .get::<&mp_schema::Transform>(id)
            .unwrap()
            .x,
        1.
    );
}

#[test]
fn replay_rebuilds_ui_after_scene_push_and_applies_recorded_insets() {
    struct Scenes;
    impl mp_platform::AssetSource for Scenes {
        fn read_bytes(&self, _: &Path) -> std::io::Result<Vec<u8>> {
            Ok(br#"{"version":1,"name":"next","canvas":{"width":200,"height":200},"root_entities":[{"id":1,"components":{"Transform":{}}}],"ui":{"root":{"type":"stack","children":[{"type":"button","label":"OK","width":100,"height":50}]}}}"#.to_vec())
        }
    }
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":200,"height":200},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app =
        GameApp::from_scene_with_source(scene, 42, std::sync::Arc::new(Scenes), "base.scene.json")
            .unwrap();
    app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
        if app.tick() == 1 {
            app.push_scene("next.scene.json");
        }
        if app.scene_revision() > 0 {
            observe_clicks(app);
        }
    });
    let script = serde_json::from_str(r#"{"insets":{"left":0,"top":50,"right":0,"bottom":0},"events":[{"tick":2,"phase":"down","x":20,"y":70},{"tick":2,"phase":"up","x":20,"y":70}]}"#).unwrap();
    run_replay(&mut app, Some(script), 3);
    assert_eq!(app.safe_area().top, 50);
    let id = app.entity(mp_core::StableId(1)).unwrap();
    assert_eq!(
        app.world()
            .world()
            .get::<&mp_schema::Transform>(id)
            .unwrap()
            .x,
        1.
    );
}
