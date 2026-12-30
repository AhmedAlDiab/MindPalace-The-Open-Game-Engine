//! Static validation tests enforcing runtime UI caps (`R16`).

use mp_schema::{
    MAX_UI_LABEL_BYTES, MAX_UI_NAMED_NODES, MAX_UI_NODES, MAX_UI_TEXTS, MAX_UI_WIDGETS,
    validate_scene,
};

fn wrap(root_children: &str) -> String {
    format!(
        r#"{{"version":1,"name":"caps","canvas":{{"width":200,"height":200}},"ui":{{"root":{{"type":"stack","children":[{root_children}]}}}}}}"#
    )
}

#[test]
fn widget_cap_accepts_max_and_rejects_max_plus_one() {
    assert_eq!(MAX_UI_WIDGETS, 256);
    let ok_items: Vec<String> = (0..MAX_UI_WIDGETS)
        .map(|i| format!(r#"{{"type":"button","label":"b{i}"}}"#))
        .collect();
    assert!(validate_scene("ok.scene.json", &wrap(&ok_items.join(","))).is_ok());

    let bad_items: Vec<String> = (0..=MAX_UI_WIDGETS)
        .map(|i| format!(r#"{{"type":"button","label":"b{i}"}}"#))
        .collect();
    let report = validate_scene("bad.scene.json", &wrap(&bad_items.join(","))).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "TOO_MANY_WIDGETS"));
}

#[test]
fn text_cap_accepts_max_and_rejects_max_plus_one() {
    assert_eq!(MAX_UI_TEXTS, 128);
    let ok_items: Vec<String> = (0..MAX_UI_TEXTS)
        .map(|i| format!(r#"{{"type":"text","text":"t{i}"}}"#))
        .collect();
    assert!(validate_scene("ok.scene.json", &wrap(&ok_items.join(","))).is_ok());

    let bad_items: Vec<String> = (0..=MAX_UI_TEXTS)
        .map(|i| format!(r#"{{"type":"text","text":"t{i}"}}"#))
        .collect();
    let report = validate_scene("bad.scene.json", &wrap(&bad_items.join(","))).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "TOO_MANY_TEXTS"));
}

#[test]
fn named_node_cap_accepts_max_and_rejects_max_plus_one() {
    assert_eq!(MAX_UI_NAMED_NODES, 256);
    let ok_items: Vec<String> = (0..MAX_UI_NAMED_NODES)
        .map(|i| format!(r#"{{"type":"button","name":"n{i}","label":"ok"}}"#))
        .collect();
    assert!(validate_scene("ok.scene.json", &wrap(&ok_items.join(","))).is_ok());

    let bad_items: Vec<String> = (0..MAX_UI_NAMED_NODES)
        .map(|i| format!(r#"{{"type":"button","name":"n{i}","label":"ok"}}"#))
        .collect();
    let root_named = format!(
        r#"{{"version":1,"name":"caps","canvas":{{"width":200,"height":200}},"ui":{{"root":{{"type":"stack","name":"root_stack","children":[{}]}}}}}}"#,
        bad_items.join(",")
    );
    let report = validate_scene("bad.scene.json", &root_named).unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "TOO_MANY_NAMED_NODES")
    );
}

#[test]
fn label_and_text_utf8_byte_cap_enforced() {
    assert_eq!(MAX_UI_LABEL_BYTES, 96);
    let exact = "a".repeat(MAX_UI_LABEL_BYTES);
    let over = "a".repeat(MAX_UI_LABEL_BYTES + 1);
    let multibyte_over = "é".repeat((MAX_UI_LABEL_BYTES / 2) + 1);

    let ok_json = wrap(&format!(
        r#"{{"type":"button","label":"{exact}"}},{{"type":"text","text":"{exact}"}}"#
    ));
    assert!(validate_scene("ok.scene.json", &ok_json).is_ok());

    for widget in [
        format!(r#"{{"type":"button","label":"{over}"}}"#),
        format!(r#"{{"type":"toggle","label":"{over}"}}"#),
        format!(r#"{{"type":"badge","label":"{over}"}}"#),
        format!(r#"{{"type":"text","text":"{multibyte_over}"}}"#),
    ] {
        let report = validate_scene("bad.scene.json", &wrap(&widget)).unwrap_err();
        assert!(
            report.errors.iter().any(|e| e.code == "LABEL_TOO_LONG"),
            "{widget}: {report:?}"
        );
    }
}

#[test]
fn filled_stack_and_grid_count_against_widget_cap() {
    let buttons: Vec<String> = (0..MAX_UI_WIDGETS)
        .map(|i| format!(r#"{{"type":"button","label":"b{i}"}}"#))
        .collect();
    let filled_stack = format!(
        r#"{{"version":1,"name":"caps","canvas":{{"width":200,"height":200}},"ui":{{"root":{{"type":"stack","fill":[0.1,0.2,0.3,1.0],"children":[{}]}}}}}}"#,
        buttons.join(",")
    );
    let report = validate_scene("stack.scene.json", &filled_stack).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "TOO_MANY_WIDGETS"));

    let filled_grid = format!(
        r#"{{"version":1,"name":"caps","canvas":{{"width":200,"height":200}},"ui":{{"root":{{"type":"grid_layout","columns":2,"fill":[0.1,0.2,0.3,1.0],"children":[{}]}}}}}}"#,
        buttons.join(",")
    );
    let grid_report = validate_scene("grid.scene.json", &filled_grid).unwrap_err();
    assert!(
        grid_report
            .errors
            .iter()
            .any(|e| e.code == "TOO_MANY_WIDGETS")
    );
}

#[test]
fn total_ui_node_cap_accepts_max_and_rejects_overflow() {
    assert_eq!(MAX_UI_NODES, 4_096);
    // Root stack is 1 node, so MAX_UI_NODES - 1 empty stack children hits the exact ceiling.
    let ok_items: Vec<&str> = (0..MAX_UI_NODES - 1)
        .map(|_| r#"{"type":"stack"}"#)
        .collect();
    assert!(validate_scene("ok_nodes.scene.json", &wrap(&ok_items.join(","))).is_ok());

    let bad_items: Vec<&str> = (0..MAX_UI_NODES).map(|_| r#"{"type":"stack"}"#).collect();
    let report = validate_scene("bad_nodes.scene.json", &wrap(&bad_items.join(","))).unwrap_err();
    assert!(report.errors.iter().any(|e| e.code == "TOO_MANY_UI_NODES"));
}
