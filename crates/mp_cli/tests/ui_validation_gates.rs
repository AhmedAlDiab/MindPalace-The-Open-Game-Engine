use std::path::Path;

use mp_schema::validate_scene;
use mp_tools::validate_scene_assets;

fn wrap_ui(ui_json: &str) -> String {
    format!(r#"{{"version":1,"name":"ui","canvas":{{"width":400,"height":400}},"ui":{ui_json}}}"#)
}

#[test]
fn ui_image_and_theme_color_and_text_size_gates_reject_invalid_values() {
    let cases = [
        (r#"{"root":{"type":"image","sprite":""}}"#, "EMPTY_FRAME"),
        (
            r#"{"root":{"type":"image","sprite":"hero","atlas":""}}"#,
            "EMPTY_ASSET_PATH",
        ),
        (
            r#"{"root":{"type":"image","sprite":"hero","tint":[1.5,0,0,1]}}"#,
            "INVALID_COLOR",
        ),
        (
            r#"{"theme":{"accent":[-0.1,0,0,1]},"root":{"type":"stack"}}"#,
            "INVALID_COLOR",
        ),
        (
            r#"{"root":{"type":"text","text":"hi","size":0}}"#,
            "INVALID_UI_SIZE",
        ),
        (
            r#"{"root":{"type":"text","text":"hi","size":5000}}"#,
            "INVALID_UI_SIZE",
        ),
    ];
    for (ui, expected_code) in cases {
        let report = validate_scene("ui.scene.json", &wrap_ui(ui)).unwrap_err();
        assert!(
            report.errors.iter().any(|e| e.code == expected_code),
            "expected {expected_code} for {ui}, got {:?}",
            report.errors
        );
    }
}

#[test]
fn ui_image_missing_atlas_frame_is_reported_by_asset_validation() {
    let dir = std::env::temp_dir().join(format!("mp-ui-img-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ui.rgba"), vec![255u8; 4 * 4 * 4]).unwrap();
    std::fs::write(
        dir.join("ui.atlas.json"),
        r#"{"version":1,"image":"ui.rgba","width":4,"height":4,"frames":{"ok":{"x":0,"y":0,"w":2,"h":2}}}"#,
    )
    .unwrap();

    let explicit_missing =
        wrap_ui(r#"{"root":{"type":"image","sprite":"missing","atlas":"ui.atlas.json"}}"#);
    let scene: mp_schema::Scene = serde_json::from_str(&explicit_missing).unwrap();
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "MISSING_ATLAS_FRAME" && e.path == "$.ui.root.sprite"),
        "{:?}",
        report.errors
    );

    let implicit_missing = wrap_ui(r#"{"root":{"type":"image","sprite":"missing"}}"#);
    let scene: mp_schema::Scene = serde_json::from_str(&implicit_missing).unwrap();
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "MISSING_ATLAS_FRAME" && e.path == "$.ui.root.sprite"),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn example_m2_arcade_scene_passes_schema_and_asset_gates() {
    let scene_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/m2_arcade/scenes/game.scene.json");
    let json = std::fs::read_to_string(&scene_path).unwrap();
    let scene = validate_scene(&scene_path.display().to_string(), &json)
        .expect("m2_arcade game.scene.json must pass schema validation");
    let report = validate_scene_assets(&scene, &scene_path);
    assert!(
        report.errors.is_empty(),
        "m2_arcade asset errors: {:?}",
        report.errors
    );
}
