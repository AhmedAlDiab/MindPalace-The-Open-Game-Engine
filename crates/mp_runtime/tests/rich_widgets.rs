//! Rich widget layout, mutation, rendering and detent haptic coverage.

use mp_platform::{HapticPrimitive, SafeAreaInsets};
use mp_render_2d::QuadBatch;
use mp_runtime::ui::{
    SliderState, UiPass, UiTheme, UiTree, WidgetEvent, WidgetKind, emit_ui_pass, format_compact,
    ui_tree_for,
};
use mp_runtime::{GameApp, HapticRequest, TouchEvent, TouchPhase};
use mp_schema::{Scene, UiDoc};

const RICH: &str = r#"{"root":{"type":"stack","width":400,"height":600,"children":[
    {"type":"progress_bar","name":"hp","value":1200,"min":0,"max":5000,"width":240,"height":28},
    {"type":"gauge","name":"xp","value":4500000,"min":0,"max":10000000,"width":120,"height":120},
    {"type":"badge","name":"tag","label":"NEW","width":80,"height":24},
    {"type":"grid_layout","name":"grid","columns":2,"gap":4,"width":300,"children":[
        {"type":"button","name":"cell1","label":"One","height":32},
        {"type":"button","name":"cell2","label":"Two","height":32},
        {"type":"button","name":"cell3","label":"Three","height":32}
    ]},
    {"type":"radial_dial","name":"dial","value":0.5,"min":0,"max":1,"detents":5,"width":140,"height":140}
]}}"#;

#[test]
fn rich_widgets_layout_render_and_mutate() {
    let doc: UiDoc = serde_json::from_str(RICH).expect("rich doc parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([400.0, 600.0], SafeAreaInsets::ZERO);
    let widgets = tree.widgets();
    assert_eq!(widgets.slot(0).unwrap().kind, WidgetKind::ProgressBar);
    assert_eq!(widgets.slot(1).unwrap().kind, WidgetKind::Gauge);
    assert_eq!(widgets.slot(2).unwrap().kind, WidgetKind::Badge);
    assert_eq!(widgets.slot(3).unwrap().kind, WidgetKind::Button);
    assert_eq!(widgets.slot(4).unwrap().kind, WidgetKind::Button);
    assert_eq!(widgets.slot(5).unwrap().kind, WidgetKind::Button);
    assert_eq!(widgets.slot(6).unwrap().kind, WidgetKind::RadialDial);
    assert!(widgets.slot(0).unwrap().show_value);
    assert_eq!(widgets.slot(6).unwrap().slider.detents, 5);

    let c1 = tree.rect(6).expect("cell1 rect");
    let c2 = tree.rect(7).expect("cell2 rect");
    let c3 = tree.rect(9).expect("cell3 rect");
    assert!(c1.width > 0.0 && c2.width > 0.0 && c3.width > 0.0);
    assert!((c1.y - c2.y).abs() < 0.01);
    assert!(c3.y > c1.y);
    assert_eq!(c1.height, 32.0);

    assert!(tree.set_slider("hp", 6000.0));
    assert_eq!(tree.widgets().slot(0).unwrap().slider.value, 5000.0);
    assert!(tree.set_label("tag", "UPDATED"));
    assert_eq!(tree.widgets().slot(2).unwrap().label.as_str(), "UPDATED");
    assert!(tree.set_slider("dial", 0.3));
    assert!((tree.widgets().slot(6).unwrap().slider.value - 0.25).abs() < 1e-4);
    assert!(!tree.set_slider("tag", 1.0));
    assert_eq!(format_compact(4_500_000.0).as_str(), "4.5M");

    let mut base = QuadBatch::with_capacity(256);
    emit_ui_pass(
        &tree,
        &UiTheme::DARK,
        None,
        [400.0, 600.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut base,
    );
    assert!(base.instances().len() >= 8);
}

#[test]
fn detent_ticks_flush_to_haptic_primitives() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"rich-ui","canvas":{"width":400,"height":400},
        "root_entities":[{"id":1}],
        "ui":{"root":{"type":"stack","width":400,"height":400,"children":[
            {"type":"slider","name":"stepped","value":0,"min":0,"max":100,"detents":3,"width":200,"height":40},
            {"type":"slider","name":"smooth","value":0,"min":0,"max":100,"width":200,"height":40},
            {"type":"radial_dial","name":"dial","value":0,"min":0,"max":100,"detents":4,"width":100,"height":100}
        ]}}}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 7).expect("app builds");
    let mut tree = ui_tree_for(&app).expect("ui tree builds");
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let stepped = tree.rect(1).expect("stepped rect");
    let smooth = tree.rect(2).expect("smooth rect");
    let dial = tree.rect(3).expect("dial rect");
    let touch = |x: f32, y: f32, phase: TouchPhase| TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us: 0,
    };
    let tick = HapticRequest::Primitive {
        primitive: HapticPrimitive::Tick,
        intensity: 1.0,
    };
    // Stepped slider: mid snaps to 50, same band is silent, far end ticks again; Up is silent.
    let sy = stepped.y + stepped.height * 0.5;
    for (frac, phase) in [
        (0.4, TouchPhase::Down),
        (0.45, TouchPhase::Move),
        (0.8, TouchPhase::Move),
        (0.8, TouchPhase::Up),
    ] {
        tree.apply_touch(
            touch(stepped.x + stepped.width * frac, sy, phase),
            app.ui_events_mut(),
        );
    }
    assert_eq!(
        app.ui_events(),
        &[
            WidgetEvent::SliderChanged {
                widget: 0,
                value: 50.0
            },
            WidgetEvent::DetentTick { widget: 0 },
            WidgetEvent::SliderChanged {
                widget: 0,
                value: 100.0
            },
            WidgetEvent::DetentTick { widget: 0 },
        ]
    );
    app.step();
    assert_eq!(app.take_haptics().collect::<Vec<_>>(), vec![tick, tick]);
    assert!(app.ui_events().is_empty());
    // Smooth slider emits changes only; no tactile ticks.
    let my = smooth.y + smooth.height * 0.5;
    for (frac, phase) in [
        (0.25, TouchPhase::Down),
        (0.6, TouchPhase::Move),
        (0.6, TouchPhase::Up),
    ] {
        tree.apply_touch(
            touch(smooth.x + smooth.width * frac, my, phase),
            app.ui_events_mut(),
        );
    }
    app.step();
    assert!(app.take_haptics().next().is_none());
    // Radial dial: edge and top each change detent; centre and Up are silent.
    let cx = dial.x + dial.width * 0.5;
    let cy = dial.y + dial.height * 0.5;
    let edge = dial.width.min(dial.height) * 0.5;
    for (x, y, phase) in [
        (cx + edge, cy, TouchPhase::Down),
        (cx, cy - edge, TouchPhase::Move),
        (cx, cy, TouchPhase::Move),
        (cx, cy, TouchPhase::Up),
    ] {
        tree.apply_touch(touch(x, y, phase), app.ui_events_mut());
    }
    app.step();
    assert_eq!(app.take_haptics().collect::<Vec<_>>(), vec![tick, tick]);
    assert!(app.ui_events().is_empty());
}

#[test]
fn rich_widget_initial_values_snap_and_nonfinite_ranges_are_safe() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","width":400,"height":400,"children":[
            {"type":"slider","name":"off","value":30,"min":0,"max":100,"detents":3,"width":100,"height":40},
            {"type":"radial_dial","name":"dial_off","value":42,"min":0,"max":100,"detents":5,"width":100,"height":100},
            {"type":"progress_bar","name":"over","value":120,"min":0,"max":100,"width":100,"height":20}
        ]}}"#,
    )
    .expect("initial rich doc parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.widgets().slot(0).unwrap().slider.value, 50.0);
    assert_eq!(tree.widgets().slot(1).unwrap().slider.value, 50.0);
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 100.0);
    let bad = SliderState {
        value: 0.0,
        min: -f32::INFINITY,
        max: f32::INFINITY,
        detents: 3,
    };
    assert!(bad.snap(f32::NAN).is_nan());
    assert_eq!(bad.snap(5.0), 5.0);
    let reversed = SliderState {
        value: 0.0,
        min: 1.0,
        max: 0.0,
        detents: 3,
    };
    assert_eq!(reversed.snap(5.0), 1.0);
}
