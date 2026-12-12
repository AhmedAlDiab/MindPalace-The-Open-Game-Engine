use super::*;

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
