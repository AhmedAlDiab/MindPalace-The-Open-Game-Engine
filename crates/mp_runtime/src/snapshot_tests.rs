use super::*;

#[test]
fn same_seed_same_hash() {
    let mut a = GameApp::from_scene(scene(), 42).unwrap();
    let mut b = GameApp::from_scene(scene(), 42).unwrap();
    a.run_ticks(600);
    b.run_ticks(600);
    assert_eq!(a.snapshot().state_hash, b.snapshot().state_hash);
    assert_eq!(a.canonical_state_string(), b.canonical_state_string());
}

#[test]
fn different_seed_changes_hash() {
    let mut a = GameApp::from_scene(scene(), 42).unwrap();
    let mut b = GameApp::from_scene(scene(), 43).unwrap();
    a.run_ticks(120);
    b.run_ticks(120);
    assert_ne!(a.snapshot().state_hash, b.snapshot().state_hash);
}

#[test]
fn snapshot_has_sorted_entities_and_components() {
    let app = GameApp::from_scene(scene(), 1).unwrap();
    let snapshot = app.snapshot();
    assert_eq!(snapshot.entities.len(), 1);
    let components = &snapshot.entities[0].components;
    assert!(components.contains_key("ShapeSdf"));
    assert!(components.contains_key("Transform"));
    assert_eq!(components.keys().cloned().collect::<Vec<_>>(), {
        let mut keys: Vec<_> = components.keys().cloned().collect();
        keys.sort();
        keys
    });
}

#[test]
fn snapshot_reads_back_from_its_own_json() {
    let app = GameApp::from_scene(scene(), 1).unwrap();
    let snapshot = app.snapshot();
    let text = serde_json::to_string(&snapshot).unwrap();
    let round_trip: Snapshot = serde_json::from_str(&text).unwrap();
    assert_eq!(round_trip.tick, snapshot.tick);
    assert_eq!(round_trip.state_hash, snapshot.state_hash);
    assert_eq!(round_trip.entities.len(), snapshot.entities.len());
    assert_eq!(round_trip.schema, SNAPSHOT_SCHEMA_URL);

    // `$schema` is advisory: a hand-written state without it still reads.
    let bare = r#"{"tick":5,"time_seconds":0.5,"state_hash":"x","entities":[]}"#;
    let parsed: Snapshot = serde_json::from_str(bare).unwrap();
    assert_eq!(parsed.schema, SNAPSHOT_SCHEMA_URL);
    assert_eq!(parsed.tick, 5);
}

#[test]
fn non_finite_component_keeps_a_distinct_hash() {
    #[derive(Clone, Debug, Serialize, Deserialize)]
    struct Broken {
        value: f32,
    }

    fn app_with(value: f32) -> GameApp {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.register_component::<Broken>("Broken");
        let id = app.world().ids().next().unwrap();
        let entity = app.entity(id).unwrap();
        app.world_mut()
            .world_mut()
            .insert_one(entity, Broken { value })
            .unwrap();
        app
    }

    let zero = app_with(0.0);
    let nan = app_with(f32::NAN);
    let plain = GameApp::from_scene(scene(), 1).unwrap();

    let nan_snapshot = nan.snapshot();
    let broken = nan_snapshot.entities[0]
        .components
        .get("Broken")
        .expect("non-finite component stays in the snapshot");
    assert_eq!(broken["value"], serde_json::json!({ "$non_finite": "nan" }));

    assert_ne!(nan_snapshot.state_hash, zero.snapshot().state_hash);
    assert_ne!(nan_snapshot.state_hash, plain.snapshot().state_hash);
}
