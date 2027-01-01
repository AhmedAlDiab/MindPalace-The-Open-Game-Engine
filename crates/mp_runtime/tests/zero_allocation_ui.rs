//! Allocation guard for the styled UI renderer (M7 upgrade).
//!
//! Proves a warmed frame — layout, touches, scroll drag/inertia, stacked
//! modals + Back, toasts, spotlight routing, Base/Scroll/Overlay emission
//! and MSDF wrap/auto-fit — allocates zero heap bytes.

mod support;

use std::collections::BTreeMap;

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, TextLayoutOptions, layout_text_opts_into};
use mp_runtime::ui::{
    FontRef, PinAnchor, UiMutations, UiPass, UiTheme, UiTree, WidgetEventSink, emit_middle,
    emit_top, emit_ui_pass, middle_passes,
};
use mp_runtime::{GameApp, TouchEvent, TouchPhase};
use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};
use mp_schema::{UiDoc, WidgetDef};
use mp_ui::UIRect;

fn font_meta() -> MsdfFontMeta {
    let glyph = |advance: f32, w: u32, h: u32| MsdfGlyph {
        x: 0,
        y: 0,
        w,
        h,
        advance,
        offset_x: 0.0,
        offset_y: 0.0,
    };
    MsdfFontMeta {
        version: 1,
        image: "font.rgba".into(),
        width: 128,
        height: 128,
        size: 48.0,
        px_range: 2.0,
        line_height: 48.0,
        glyphs: BTreeMap::from([
            ("A".to_string(), glyph(30.0, 20, 30)),
            ("B".to_string(), glyph(30.0, 20, 30)),
            ("H".to_string(), glyph(30.0, 20, 30)),
            ("E".to_string(), glyph(30.0, 20, 30)),
            ("L".to_string(), glyph(30.0, 20, 30)),
            ("O".to_string(), glyph(30.0, 20, 30)),
            (" ".to_string(), glyph(12.0, 0, 0)),
            (".".to_string(), glyph(10.0, 6, 6)),
        ]),
    }
}

fn doc() -> UiDoc {
    let mut doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","name":"root","width":400,"height":800,"children":[
            {"type":"button","name":"play","label":"Play Now Please","width":200,"height":80},
            {"type":"toggle","name":"sound","label":"Sound","on":true,"width":160,"height":64},
            {"type":"slider","name":"volume","value":0.4,"min":0,"max":1,"width":240,"height":48},
            {"type":"text","text":"Hello traveler AAAAAAAA","width":180,"height":96},
            {"type":"scroll","name":"list","width":200,"height":160,"max_offset":120,"children":[
                {"type":"button","label":"Row One","width":180,"height":60}
            ]},
            {"type":"modal","name":"modal","open":true,"children":[
                {"type":"button","name":"dismiss","label":"Dismiss Me","width":200,"height":80}
            ]},
            {"type":"progress_bar","name":"hp","value":1200,"min":0,"max":5000,"width":200,"height":20},
            {"type":"gauge","name":"xp","value":4500000,"min":0,"max":10000000,"width":48,"height":48},
            {"type":"badge","name":"tag","label":"NEW","width":64,"height":20},
            {"type":"grid_layout","name":"grid","width":240,"columns":2,"gap":4,"children":[
                {"type":"button","name":"cell1","label":"One","height":20},
                {"type":"button","name":"cell2","label":"Two","height":20},
                {"type":"button","name":"cell3","label":"Three","height":20}
            ]},
            {"type":"radial_dial","name":"dial","value":0.5,"min":0,"max":1,"detents":5,"width":48,"height":48}
        ]}}"#,
    )
    .unwrap();
    let WidgetDef::Stack(root) = &mut doc.root else {
        unreachable!("fixture root is a stack");
    };
    for _ in 0..8 {
        root.children.push(
            serde_json::from_str(
                r#"{"type":"scroll","width":10,"height":10,"children":[
                {"type":"button","label":"A","width":10,"height":10}
            ]}"#,
            )
            .unwrap(),
        );
    }
    doc
}

fn touch(x: f32, y: f32, phase: TouchPhase, timestamp_us: u64) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us,
    }
}

#[test]
fn one_hundred_twenty_styled_ui_frames_do_not_allocate() {
    let meta = font_meta();
    let font = FontRef {
        meta: &meta,
        slot: 1,
    };
    let theme = UiTheme::DARK;
    let mut fixture = doc();
    let WidgetDef::Stack(root) = &mut fixture.root else {
        unreachable!()
    };
    root.children.push(
        serde_json::from_str(r#"{"type":"image","sprite":"badge","width":16,"height":16}"#)
            .unwrap(),
    );
    let mut tree = UiTree::from_doc(&fixture);
    // Atlas resolution is setup work; measure drawing the resolved sprite every frame.
    let image_id = tree.widgets().len() as u16 - 1;
    let image = &mut tree.widgets_mut().slot_mut(image_id).unwrap().image;
    image.resolved = true;
    image.uv = [0.0, 0.0, 1.0, 1.0];
    image.slot = 2;
    let mut sink = WidgetEventSink::new();
    let mut mutations = UiMutations::new();
    assert!(mutations.set_label("play", "Play Now"));
    assert!(mutations.set_toggle("sound", true));
    assert!(mutations.set_slider("volume", 0.4));
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"alloc_ui_pins","canvas":{"width":400,"height":800}}"#,
    )
    .unwrap();
    let app: GameApp = GameApp::from_scene(scene, 11).unwrap();
    let mut base = QuadBatch::with_capacity(1024);
    let mut scroll = QuadBatch::with_capacity(1024);
    let mut overlay = QuadBatch::with_capacity(1024);
    let mut text_quads = Vec::new();
    let insets = SafeAreaInsets::new(0, 40, 0, 20);
    let canvas = [400.0f32, 800.0];
    tree.update(canvas, insets);
    assert!(tree.set_pin_point("tag", [200.0, 400.0]));
    assert!(tree.set_pin_anchor("tag", PinAnchor::Center, true));
    tree.spotlight_mut().set(UIRect {
        x: 10.0,
        y: 10.0,
        width: 200.0,
        height: 80.0,
    });
    tree.toasts_mut().push("Saved to cloud", 30.0);

    // Warm every path before measuring.
    for _ in 0..4 {
        tree.update(canvas, insets);
        tree.update_world_pins(&app);
        tree.apply_mutations(&mutations);
        assert!(tree.set_slider("hp", 3600.0));
        assert!(tree.set_label("tag", "LV 10"));
        assert!(tree.set_slider("dial", 0.75));
        tree.step(1.0);
        base.clear();
        emit_ui_pass(
            &tree,
            &theme,
            Some(font),
            canvas,
            insets,
            UiPass::Base,
            &mut base,
        );
        overlay.clear();
        emit_top(&tree, &theme, Some(font), canvas, insets, &mut overlay);
        text_quads.clear();
        let _ = layout_text_opts_into(
            &meta,
            1,
            "Hello traveler AAAAAAAA wrapping nicely now",
            [10.0, 10.0],
            28.0,
            [1.0; 4],
            0.0,
            &TextLayoutOptions {
                max_width: Some(180.0),
                max_height: Some(96.0),
                ..TextLayoutOptions::default()
            },
            &mut text_quads,
        );
    }

    let before = support::begin();
    for frame in 0..120u64 {
        tree.update(canvas, insets);
        tree.update_world_pins(&app);
        tree.apply_mutations(&mutations);
        assert!(tree.set_label("play", "Play Now Please"));
        assert!(tree.set_toggle("sound", true));
        assert!(tree.set_slider("volume", 0.4));
        assert!(tree.set_slider("hp", 3600.0));
        assert!(tree.set_label("tag", "LV 10"));
        assert!(tree.set_slider("dial", 0.75));
        tree.step(1.0 / 60.0);
        let us = frame * 1_000_000 / 60;
        if frame < 60 {
            tree.apply_touch(touch(60.0, 40.0, TouchPhase::Down, us), &mut sink);
            tree.apply_touch(touch(60.0, 40.0, TouchPhase::Up, us + 1_000), &mut sink);
        } else if frame == 60 {
            assert!(tree.handle_back(&mut sink));
            tree.spotlight_mut().clear();
        } else {
            // First scroll follows the root, button, toggle, slider and text.
            const SCROLL: u16 = 5;
            let rect = tree.rect(SCROLL as usize).unwrap();
            let drag = |dy, phase| touch(rect.x + 100.0, rect.y + dy, phase, us);
            match frame {
                61 => assert!(tree.apply_touch(drag(120.0, TouchPhase::Down), &mut sink)),
                63 => {
                    assert!(tree.apply_touch(drag(90.0, TouchPhase::Move), &mut sink));
                    assert_eq!(tree.scroll_offset_of_node(SCROLL), 30.0);
                }
                64 => {
                    assert!(tree.apply_touch(drag(90.0, TouchPhase::Up), &mut sink));
                    assert_eq!(tree.scroll_offset_of_node(SCROLL), 30.0);
                }
                // A 30 px drag over two ticks coasts 15 px in the first free tick.
                65 => assert!((tree.scroll_offset_of_node(SCROLL) - 45.0).abs() < 0.01),
                _ => {}
            }
        }
        base.clear();
        emit_ui_pass(
            &tree,
            &theme,
            Some(font),
            canvas,
            insets,
            UiPass::Base,
            &mut base,
        );

        assert!(
            base.instances()
                .iter()
                .any(|quad| quad.mode() == mp_render_2d::QUAD_MODE_SPRITE && quad.atlas_id() == 2)
        );
        let mut count = 0;
        for pass in middle_passes(&tree) {
            if matches!(pass, UiPass::Scroll(_)) {
                count += 1;
            }
            scroll.clear();
            emit_middle(&tree, &theme, Some(font), canvas, pass, &mut scroll);
        }
        assert_eq!(count, 9);
        overlay.clear();
        emit_top(&tree, &theme, Some(font), canvas, insets, &mut overlay);
        text_quads.clear();
        let _ = layout_text_opts_into(
            &meta,
            1,
            "Hello traveler AAAAAAAA wrapping nicely now",
            [10.0, 10.0],
            28.0,
            [1.0; 4],
            0.0,
            &TextLayoutOptions {
                max_width: Some(180.0),
                max_height: Some(96.0),
                ..TextLayoutOptions::default()
            },
            &mut text_quads,
        );
        sink.clear();
    }
    let after = support::end();
    assert_eq!(
        before, after,
        "styled UI frame allocated on the heap (before={before}, after={after})"
    );
}

#[test]
fn warmed_font_visibility_rejections_and_entity_quads_request_zero_bytes() {
    let mut source = mp_platform::assets::MemoryAssetSource::new(16 * 1024, 1);
    source
        .insert(
            "assets/fonts/ui.msdf.json",
            serde_json::to_vec(&font_meta()).unwrap(),
        )
        .unwrap();
    let scene = serde_json::from_str(
        r#"{
        "version":1,"name":"hot-font","canvas":{"width":400,"height":800},
        "root_entities":[{"id":1,"components":{"Transform":{},"TextMsdf":{
            "font":"../assets/fonts/ui.msdf.json","text":"HELLO"}}}],
        "ui":{"root":{"type":"text","name":"title","text":"HELLO"}}
    }"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene_with_source(
        scene,
        1,
        std::sync::Arc::new(source),
        "scenes/level.scene.json",
    )
    .unwrap();
    let missing_scene = serde_json::from_str(
        r#"{
        "version":1,"name":"missing","canvas":{"width":400,"height":800},
        "root_entities":[{"id":1,"components":{"Transform":{},"TextMsdf":{
            "font":"missing.msdf.json","text":"HELLO"}}}]
    }"#,
    )
    .unwrap();
    let missing = GameApp::from_scene(missing_scene, 1).unwrap();
    let oversized = "é".repeat(49);
    let mut tree = None;
    app.present_headless_ui(&mut tree);
    let mut quads = Vec::with_capacity(16);
    app.quads_into(&mut quads);
    assert_eq!(quads.len(), 5);
    let slot = app.first_font().unwrap().texture_slot_id;
    for _ in 0..4 {
        assert!(app.font_asset("assets/fonts/ui.msdf.json").is_some());
        assert!(app.font_asset("missing.msdf.json").is_none());
        assert!(app.ui_is_visible("title"));
        assert!(!app.ui_set_label("title", &oversized));
        assert_eq!(missing.missing_text_fonts(), 1);
    }
    app.reset_dropped_labels();
    let misses = app.missed_name_lookups();
    let before = support::begin();
    for _ in 0..120 {
        for reference in [
            "../assets/fonts/ui.msdf.json",
            "assets/fonts/ui.msdf.json",
            "..\\assets\\fonts\\ui.msdf.json",
        ] {
            assert_eq!(app.font_asset(reference).unwrap().texture_slot_id, slot);
        }
        assert!(app.font_asset("missing.msdf.json").is_none());
        assert!(app.ui_is_visible("title"));
        assert!(!app.ui_is_visible("missing"));
        assert!(!app.ui_is_visible(""));
        assert!(!app.ui_set_label("title", &oversized));
        assert_eq!(app.missing_text_fonts(), 0);
        assert_eq!(missing.missing_text_fonts(), 1);
        app.quads_into(&mut quads);
        assert_eq!(quads.len(), 5);
    }
    let after = support::end();
    assert_eq!(before, 0);
    assert_eq!(after, 0, "warmed font/UI operations requested heap bytes");
    assert_eq!(app.dropped_labels(), 120);
    assert_eq!(app.missed_name_lookups(), misses);
}
