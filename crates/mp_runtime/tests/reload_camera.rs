use mp_runtime::{BuildError, GameApp};
use mp_schema::{Scene, validate_scene};

fn scene() -> Scene {
    serde_json::from_str(r#"{"version":1,"name":"reload","canvas":{"width":128,"height":256},"root_entities":[{"id":99,"components":{"Camera2D":{"x":17,"y":29,"zoom":2}}},{"id":3,"components":{"Transform":{"x":1,"y":2}}}]}"#).unwrap()
}

#[test]
fn array_order_reload_matches_initial_camera_and_duplicate_is_atomic() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.run_ticks(2);
    app.reload_scene(scene()).unwrap();
    assert_eq!(
        app.camera(),
        GameApp::from_scene(scene(), 42).unwrap().camera()
    );
    let before = app.canonical_state_string();
    let mut bad = scene();
    let mut camera = bad.root_entities[0].clone();
    camera.id = Some(1);
    bad.root_entities.push(camera);
    let report = validate_scene("bad", &serde_json::to_string(&bad).unwrap()).unwrap_err();
    assert_eq!(report.errors[0].code, "DUPLICATE_CAMERA");
    assert_eq!(app.reload_scene(bad), Err(BuildError::DuplicateCamera));
    assert_eq!(app.canonical_state_string(), before);
    let mut without = scene();
    without.root_entities.remove(0);
    app.reload_scene(without).unwrap();
    assert_eq!((app.camera().x, app.camera().y), (64., 128.));
}
