//! UI diagnostic tests, kept in their own file to keep `diagnostics.rs` small.

use super::*;

use mp_platform::SafeAreaInsets;
use mp_schema::UiDoc;
use mp_schema::assets::MsdfGlyph;
use std::collections::BTreeMap;

fn test_font() -> mp_schema::assets::MsdfFontMeta {
    let glyph = |advance: f32, w: u32, h: u32| MsdfGlyph {
        x: 0,
        y: 0,
        w,
        h,
        advance,
        offset_x: 0.0,
        offset_y: 0.0,
    };
    mp_schema::assets::MsdfFontMeta {
        version: 1,
        image: "font.rgba".into(),
        width: 128,
        height: 128,
        size: 48.0,
        px_range: 2.0,
        line_height: 48.0,
        glyphs: BTreeMap::from([
            ("A".to_string(), glyph(30.0, 20, 30)),
            (" ".to_string(), glyph(12.0, 0, 0)),
            (".".to_string(), glyph(10.0, 6, 6)),
        ]),
    }
}

#[test]
fn long_label_is_flagged_truncated() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
             "width":100,"height":48}]}}"#,
    )
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let meta = test_font();
    let font = FontRef {
        meta: &meta,
        slot: 1,
    };
    let diag = diagnose_ui(&tree, &UiTheme::DARK, Some(font), [200.0, 200.0]);
    assert_eq!(diag.widgets.len(), 1);
    assert_eq!(diag.widgets[0].kind, "button");
    assert!(diag.widgets[0].truncated, "diag: {:?}", diag.widgets[0]);
    assert!(!diag.warnings.is_empty());
}

#[test]
fn off_canvas_widget_is_flagged() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"Hi","width":400,"height":48}]}}"#,
    )
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    assert!(diag.widgets[0].out_of_bounds, "diag: {:?}", diag.widgets[0]);
}

#[test]
fn summary_caps_problems_but_counts_every_widget() {
    let children = (0..12)
        .map(|i| format!(r#"{{"type":"button","label":"B{i}","width":400,"height":48}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let doc: UiDoc = serde_json::from_str(&format!(
        r#"{{"root":{{"type":"stack","children":[{children}]}}}}"#
    ))
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    let summary = diag.summary();
    assert_eq!(summary.widget_count, 12);
    assert_eq!(summary.problem_count, 12);
    assert_eq!(summary.problems.len(), MAX_PROBLEMS);
    assert_eq!(summary.warnings.len(), MAX_SUMMARY_WARNINGS);
}

#[test]
fn a_labelled_screen_without_a_font_warns() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"Play","width":100,"height":48}]}}"#,
    )
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    assert_eq!(diag.widgets.len(), 1);
    assert!(
        diag.warnings
            .iter()
            .any(|warning| warning == "text metrics unavailable: no font resolved"),
        "warnings: {:?}",
        diag.warnings
    );
    let summary = diag.summary();
    assert_eq!(summary.unmeasured_labels, 1);
    assert!(
        serde_json::to_value(&summary)
            .unwrap()
            .get("unmeasured_labels")
            .is_some(),
        "the count must be a number agents can branch on"
    );
}

#[test]
fn a_measured_screen_reports_no_unmeasured_labels() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"Play","width":100,"height":48}]}}"#,
    )
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let meta = test_font();
    let font = FontRef {
        meta: &meta,
        slot: 1,
    };
    let summary = diagnose_ui(&tree, &UiTheme::DARK, Some(font), [200.0, 200.0]).summary();
    assert_eq!(summary.unmeasured_labels, 0);
}

#[test]
fn a_screen_over_the_widget_cap_warns_about_dropped_widgets() {
    let children = (0..(MAX_WIDGETS + 6))
        .map(|i| format!(r#"{{"type":"button","label":"B{i}","width":40,"height":20}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let doc: UiDoc = serde_json::from_str(&format!(
        r#"{{"root":{{"type":"stack","children":[{children}]}}}}"#
    ))
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    assert_eq!(diag.widgets.len(), MAX_WIDGETS);
    assert_eq!(diag.summary().dropped_widgets, 6);
    assert!(
        diag.warnings
            .iter()
            .any(|warning| warning == &format!("widget cap ({MAX_WIDGETS}) exceeded: 6 widget(s) dropped")),
        "warnings: {:?}",
        diag.warnings
    );
}

#[test]
fn clean_screen_summary_is_empty() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"Hi","width":100,"height":48}]}}"#,
    )
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let summary = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]).summary();
    assert_eq!(summary.widget_count, 1);
    assert_eq!(summary.problem_count, 0);
    let json = serde_json::to_value(&summary).unwrap();
    for key in [
        "truncated_labels",
        "dropped_widgets",
        "dropped_names",
        "dropped_pins",
        "dropped_events",
    ] {
        assert!(json.get(key).is_none());
    }
    assert!(summary.problems.is_empty());
}

#[test]
fn event_overflow_is_counted_and_reported_after_the_sink_is_drained() {
    use crate::TouchPhase;
    use crate::ui::WidgetEventSink;
    use mp_ui::UIRect;

    let doc: UiDoc =
        serde_json::from_str(r#"{"root":{"type":"toggle","label":"","width":100,"height":40}}"#)
            .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let mut sink = WidgetEventSink::new();
    let rect = UIRect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };
    for _ in 0..65 {
        tree.widgets_mut()
            .touch(0, [5.0, 5.0], rect, TouchPhase::Down, 0, &mut sink);
        tree.widgets_mut()
            .touch(0, [5.0, 5.0], rect, TouchPhase::Up, 0, &mut sink);
    }
    assert_eq!(sink.len(), 64);
    assert_eq!(sink.dropped_events(), 1);
    assert_eq!(tree.widgets().dropped_events(), 1);
    sink.clear();
    tree.widgets_mut()
        .touch(0, [5.0, 5.0], rect, TouchPhase::Down, 0, &mut sink);
    tree.widgets_mut()
        .touch(0, [5.0, 5.0], rect, TouchPhase::Up, 0, &mut sink);
    assert_eq!(tree.widgets().dropped_events(), 1);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    let warning = "widget event cap (64) exceeded: 1 event(s) dropped";
    assert_eq!(diag.summary().dropped_events, 1);
    assert!(diag.warnings.iter().any(|item| item == warning));
    assert!(diag.summary().warnings.iter().any(|item| item == warning));
}

#[test]
fn overlong_authored_labels_are_counted_at_utf8_boundaries() {
    let fits = "x".repeat(96);
    let long = format!("{}é", "x".repeat(95));
    let doc: UiDoc = serde_json::from_value(serde_json::json!({"root": {"type": "stack", "children": [
        {"type":"text", "text":long}, {"type":"toggle", "label":fits}, {"type":"button", "label":long}
    ]}})).unwrap();
    let tree = UiTree::from_doc(&doc);
    assert_eq!(tree.widgets().slot(1).unwrap().label.as_str().len(), 95);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0; 2]);
    assert_eq!(diag.truncated_labels, 2);
    assert_eq!(
        serde_json::to_value(diag.summary()).unwrap()["truncated_labels"],
        2
    );
}

#[test]
fn text_nodes_count_as_unmeasured_without_font_and_unresolved_images_warn() {
    let doc: UiDoc = serde_json::from_value(serde_json::json!({
        "root": {
            "type": "stack",
            "children": [
                {"type": "text", "text": "Score: 100", "size": 24.0},
                {"type": "image", "sprite": "missing_icon", "width": 32.0, "height": 32.0}
            ]
        }
    }))
    .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
    assert_eq!(diag.unmeasured_labels, 1);
    assert!(
        diag.warnings
            .iter()
            .any(|w| w.contains("unresolved sprite `missing_icon`")),
        "{:?}",
        diag.warnings
    );
}
