//! Wave 16 integration tests for UI disabled-state latch clearing and nested modal overlay layout.

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_runtime::ui::{
    UiPass, UiTheme, UiTree, WidgetEvent, emit_middle, emit_ui_pass, ui_diagnostics_for,
};
use mp_runtime::{GameApp, TouchEvent, TouchPhase};
use mp_schema::{Canvas, Scene, UiDoc};

fn app_from_ui(ui_json: &str, width: u32, height: u32) -> GameApp {
    let ui: UiDoc = serde_json::from_str(ui_json).expect("valid UI doc");
    let scene = Scene {
        version: 1,
        name: "wave16_ui".into(),
        demo_motion: false,
        canvas: Canvas {
            width,
            height,
            background: [0.0; 4],
        },
        root_entities: Vec::new(),
        ui: Some(ui),
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    GameApp::from_scene(scene, 1).expect("build app")
}

fn touch_at(x: f32, y: f32, phase: TouchPhase) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

fn button_fill(tree: &UiTree, theme: &UiTheme, pass: UiPass, idx: usize) -> [f32; 4] {
    let mut batch = QuadBatch::with_capacity(16);
    emit_ui_pass(
        tree,
        theme,
        None,
        [400.0, 300.0],
        SafeAreaInsets::ZERO,
        pass,
        &mut batch,
    );
    batch.instances()[idx].color_rgba
}

#[test]
fn authored_disabled_widget_toggles_hit_testing_and_visual_styling_cleanly() {
    let mut app = app_from_ui(
        r#"{"root":{"type":"stack","width":400,"height":300,"children":[
            {"type":"button","name":"cta","label":"Go","width":160,"height":48,"disabled":true},
            {"type":"modal","name":"dlg","open":false,"children":[
                {"type":"button","name":"m_ok","label":"OK","width":120,"height":48,"disabled":true}
            ]}
        ]}}"#,
        400,
        300,
    );
    let theme = UiTheme::DARK;
    let mut ui = None;
    app.present_headless_ui(&mut ui);

    // Initially authored disabled: blocks clicks and renders disabled fill.
    let tree = ui.as_mut().unwrap();
    let diag = ui_diagnostics_for(tree, &theme, None, [400.0, 300.0]);
    assert!(diag.widgets[0].disabled);
    assert_eq!(
        button_fill(tree, &theme, UiPass::Base, 0),
        theme.lin(theme.surface_disabled)
    );
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Down), app.ui_events_mut()));
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Up), app.ui_events_mut()));
    assert!(app.ui_events().is_empty());

    // Toggle false: clickable and visually enabled.
    assert!(app.ui_set_disabled("cta", false));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    let diag = ui_diagnostics_for(tree, &theme, None, [400.0, 300.0]);
    assert!(!diag.widgets[0].disabled);
    assert_eq!(
        button_fill(tree, &theme, UiPass::Base, 0),
        theme.lin(theme.surface)
    );
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Down), app.ui_events_mut()));
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Up), app.ui_events_mut()));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    app.ui_events_mut().clear();

    // Mid-press disable clears pressed latch so re-enable + Up cannot fire a stale click.
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Down), app.ui_events_mut()));
    assert!(tree.widgets().slot(0).unwrap().button.pressed);
    assert!(app.ui_set_disabled("cta", true));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    assert!(!tree.widgets().slot(0).unwrap().button.pressed);
    assert_eq!(
        button_fill(tree, &theme, UiPass::Base, 0),
        theme.lin(theme.surface_disabled)
    );
    assert!(tree.apply_touch(touch_at(40.0, 20.0, TouchPhase::Up), app.ui_events_mut()));
    assert!(app.ui_events().is_empty());

    // Modal button authored disabled also cleanly toggles true -> false -> true.
    assert!(app.ui_set_modal_open("dlg", true));
    assert!(app.ui_set_disabled("m_ok", false));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    let ok_rect = tree.rect(3).expect("modal button rect");
    let ok_center = ok_rect.center();
    let ok_id = tree.widget_by_name("m_ok").unwrap();
    assert!(!tree.widgets().slot(ok_id).unwrap().disabled);
    assert!(tree.apply_touch(
        touch_at(ok_center[0], ok_center[1], TouchPhase::Down),
        app.ui_events_mut()
    ));
    assert!(tree.apply_touch(
        touch_at(ok_center[0], ok_center[1], TouchPhase::Up),
        app.ui_events_mut()
    ));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: ok_id }]);
    app.ui_events_mut().clear();
    assert!(app.ui_set_disabled("m_ok", true));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    assert!(tree.apply_touch(
        touch_at(ok_center[0], ok_center[1], TouchPhase::Down),
        app.ui_events_mut()
    ));
    assert!(tree.apply_touch(
        touch_at(ok_center[0], ok_center[1], TouchPhase::Up),
        app.ui_events_mut()
    ));
    assert!(app.ui_events().is_empty());
}

#[test]
fn nested_modal_overlay_centers_in_viewport_and_hidden_modal_blocks_nothing() {
    let mut app = app_from_ui(
        r#"{"root":{"type":"stack","direction":"column","width":400,"height":300,"children":[
            {"type":"button","name":"top_hud","label":"Top","width":200,"height":48},
            {"type":"stack","name":"hud_row","direction":"column","width":200,"height":64,"gap":8,"children":[
                {"type":"button","name":"row_a","label":"A","width":120,"height":24},
                {"type":"modal","name":"nested_modal","open":true,"children":[
                    {"type":"button","name":"modal_btn","label":"OK","width":100,"height":40}
                ]},
                {"type":"button","name":"row_b","label":"B","width":120,"height":24}
            ]}
        ]}}"#,
        400,
        300,
    );
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();

    // Sibling buttons inside hud_row are undisplaced by the nested modal.
    let row_a = tree.rect(3).expect("row_a rect");
    let modal_rect = tree.rect(4).expect("nested_modal rect");
    let modal_btn = tree.rect(5).expect("modal_btn rect");
    let row_b = tree.rect(6).expect("row_b rect");
    assert_eq!((row_a.x, row_a.y), (0.0, 48.0));
    assert_eq!((row_b.x, row_b.y), (0.0, 80.0));

    // Nested modal fills viewport (0, 0, 400, 300) and centers its child.
    assert_eq!(
        (
            modal_rect.x,
            modal_rect.y,
            modal_rect.width,
            modal_rect.height
        ),
        (0.0, 0.0, 400.0, 300.0)
    );
    assert_eq!(
        (modal_btn.x, modal_btn.y, modal_btn.width, modal_btn.height),
        (150.0, 130.0, 100.0, 40.0)
    );
    assert!(tree.has_open_modal());

    // Hiding the open modal removes overlay quads and unblocks underlying HUD buttons.
    assert!(app.ui_set_visible("nested_modal", false));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    assert!(!tree.has_open_modal());
    let mut overlay = QuadBatch::with_capacity(16);
    emit_middle(
        tree,
        &UiTheme::DARK,
        None,
        [400.0, 300.0],
        UiPass::Overlay,
        &mut overlay,
    );
    assert!(
        overlay.is_empty(),
        "hidden modal must emit zero overlay quads"
    );
    let top_center = tree.rect(1).unwrap().center();
    let top_id = tree.widget_by_name("top_hud").unwrap();
    assert_eq!(tree.hit_map().hit(top_center), Some(top_id));
    assert!(tree.apply_touch(
        touch_at(top_center[0], top_center[1], TouchPhase::Down),
        app.ui_events_mut()
    ));
    assert!(tree.apply_touch(
        touch_at(top_center[0], top_center[1], TouchPhase::Up),
        app.ui_events_mut()
    ));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: top_id }]);
    app.ui_events_mut().clear();

    // Hidden modal center receives zero hit-test input.
    let btn_center = modal_btn.center();
    assert_eq!(tree.hit_map().hit(btn_center), None);

    // Closed modal also leaves siblings undisplaced and emits zero overlay quads.
    assert!(app.ui_set_visible("nested_modal", true));
    assert!(app.ui_set_modal_open("nested_modal", false));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    assert!(!tree.has_open_modal());
    assert_eq!(
        (tree.rect(3).unwrap().y, tree.rect(6).unwrap().y),
        (48.0, 80.0)
    );
    overlay.clear();
    emit_middle(
        tree,
        &UiTheme::DARK,
        None,
        [400.0, 300.0],
        UiPass::Overlay,
        &mut overlay,
    );
    assert!(overlay.is_empty());
    assert_eq!(tree.hit_map().hit(btn_center), None);
}
