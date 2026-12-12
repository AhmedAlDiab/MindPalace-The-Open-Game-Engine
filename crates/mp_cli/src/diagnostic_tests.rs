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
