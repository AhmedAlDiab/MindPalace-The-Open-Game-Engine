//! Widget name schema round-trip and validation tests.

use mp_schema::{UiDoc, WidgetDef, validate_scene};

fn scene(root: &str) -> String {
    format!(
        r#"{{"version":1,"name":"ui","canvas":{{"width":200,"height":200}},"ui":{{"root":{root}}}}}"#
    )
}

#[test]
fn widget_name_round_trips_and_is_omitted_when_none() {
    let doc: UiDoc =
        serde_json::from_str(r#"{"root":{"type":"button","label":"Play","name":"play"}}"#)
            .expect("named button parses");
    let WidgetDef::Button(button) = &doc.root else {
        panic!("root is a button");
    };
    assert_eq!(button.name.as_deref(), Some("play"));
    let encoded = serde_json::to_string(&UiDoc::default()).unwrap();
    assert!(!encoded.contains("name"), "{encoded}");
    assert!(
        serde_json::from_str::<UiDoc>(
            r#"{"root":{"type":"button","label":"Play","name":"play","nope":1}}"#
        )
        .is_err()
    );
}

#[test]
fn names_validate_as_non_empty_bounded_and_unique() {
    let name_32 = "a".repeat(32);
    let root = format!(r#"{{"type":"button","label":"X","name":"{name_32}"}}"#);
    assert!(validate_scene("ui.scene.json", &scene(&root)).is_ok());

    let name_33 = "a".repeat(33);
    let root = format!(r#"{{"type":"button","label":"X","name":"{name_33}"}}"#);
    let report = validate_scene("ui.scene.json", &scene(&root)).unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.path == "$.ui.root.name" && e.code == "INVALID_WIDGET_NAME"),
        "{report:?}"
    );

    let report = validate_scene(
        "ui.scene.json",
        &scene(r#"{"type":"button","label":"X","name":""}"#),
    )
    .unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.path == "$.ui.root.name" && e.code == "EMPTY_WIDGET_NAME"),
        "{report:?}"
    );

    let duplicate = r#"{"type":"stack","name":"panel","children":[
        {"type":"button","label":"X","name":"panel"}
    ]}"#;
    let report = validate_scene("ui.scene.json", &scene(duplicate)).unwrap_err();
    assert!(
        report.errors.iter().any(|e| {
            e.path == "$.ui.root.children[0].name" && e.code == "DUPLICATE_WIDGET_NAME"
        }),
        "{report:?}"
    );

    let unnamed = r#"{"type":"stack","children":[
        {"type":"button","label":"A","width":40,"height":40},
        {"type":"button","label":"B","width":40,"height":40}
    ]}"#;
    assert!(validate_scene("ui.scene.json", &scene(unnamed)).is_ok());

    let distinct = r#"{"type":"stack","children":[
        {"type":"button","label":"A","name":"first"},
        {"type":"button","label":"B","name":"second"}
    ]}"#;
    assert!(validate_scene("ui.scene.json", &scene(distinct)).is_ok());

    let nested = r#"{"type":"stack","children":[
        {"type":"scroll","name":"box","children":[
            {"type":"text","text":"Hi","name":"box"}
        ]}
    ]}"#;
    let report = validate_scene("ui.scene.json", &scene(nested)).unwrap_err();
    assert!(
        report.errors.iter().any(|e| {
            e.path == "$.ui.root.children[0].children[0].name" && e.code == "DUPLICATE_WIDGET_NAME"
        }),
        "{report:?}"
    );
}
