use mp_schema::{MAX_REASONABLE_ZOOM, MIN_ZOOM, Scene, validate_scene};

#[test]
fn camera_zoom_endpoints_are_accepted_and_neighbors_rejected() {
    assert_eq!(MIN_ZOOM, 0.01);
    assert_eq!(MAX_REASONABLE_ZOOM, 1024.0);
    for (zoom, accepted) in [
        (MIN_ZOOM, true),
        (MAX_REASONABLE_ZOOM, true),
        (MIN_ZOOM.next_down(), false),
        (MAX_REASONABLE_ZOOM.next_up(), false),
    ] {
        let json = format!(
            r#"{{"version":1,"name":"zoom","canvas":{{"width":200,"height":100}},"root_entities":[{{"id":1,"components":{{"Camera2D":{{"x":100,"y":50,"zoom":{zoom}}}}}}}]}}"#
        );
        // Parsing preserves authored data; semantic validation enforces the bounds.
        let scene: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(
            scene.root_entities[0]
                .components
                .camera_2d
                .as_ref()
                .unwrap()
                .zoom,
            zoom
        );
        let result = validate_scene("zoom.scene.json", &json);
        assert_eq!(result.is_ok(), accepted, "zoom={zoom}: {result:?}");
        if !accepted {
            let report = result.unwrap_err();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.code == "INVALID_ZOOM"
                        && error.path.ends_with("Camera2D.zoom"))
            );
        }
    }
}
