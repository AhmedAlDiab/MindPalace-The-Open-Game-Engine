//! Zero-allocation guard for enlarged UI capacity (`EG-01`: 256 widgets / 128 texts).
//!
//! Proves a warmed frame — layout, `emit_ui_pass`, and `apply_touch` hit-testing
//! across 256 widgets and 128 text nodes — performs zero Rust heap allocations.

mod support;

use std::collections::BTreeMap;

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_runtime::ui::{FontRef, UiPass, UiTheme, UiTree, WidgetEventSink, emit_ui_pass};
use mp_runtime::{TouchEvent, TouchPhase};
use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};
use mp_schema::{ButtonDef, MAX_UI_TEXTS, MAX_UI_WIDGETS, StackDef, TextDef, UiDoc, WidgetDef};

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
        size: 32.0,
        px_range: 2.0,
        line_height: 32.0,
        glyphs: BTreeMap::from([
            ("A".to_string(), glyph(18.0, 14, 20)),
            ("0".to_string(), glyph(18.0, 14, 20)),
            (" ".to_string(), glyph(8.0, 0, 0)),
        ]),
    }
}

fn capacity_doc() -> UiDoc {
    let mut children = Vec::with_capacity(MAX_UI_WIDGETS + MAX_UI_TEXTS);
    for i in 0..MAX_UI_WIDGETS {
        children.push(WidgetDef::Button(ButtonDef {
            name: Some(format!("b{i}")),
            label: "A".to_owned(),
            width: Some(10.0),
            height: Some(10.0),
            ..ButtonDef::default()
        }));
    }
    for i in 0..MAX_UI_TEXTS {
        children.push(WidgetDef::Text(TextDef {
            name: Some(format!("t{i}")),
            text: "A0".to_owned(),
            width: Some(20.0),
            height: Some(10.0),
            ..TextDef::default()
        }));
    }
    UiDoc {
        root: WidgetDef::Stack(StackDef {
            name: Some("root".to_owned()),
            width: Some(1080.0),
            height: Some(2400.0),
            children,
            ..StackDef::default()
        }),
        theme: None,
    }
}

#[test]
fn full_capacity_256_widgets_128_texts_zero_alloc_and_hit_tests() {
    assert_eq!(MAX_UI_WIDGETS, 256);
    assert_eq!(MAX_UI_TEXTS, 128);

    let doc = capacity_doc();
    let mut tree = UiTree::from_doc(&doc);
    let canvas = [1080.0_f32, 2400.0_f32];
    let insets = SafeAreaInsets::default();
    let theme = UiTheme::default();
    let meta = font_meta();
    let font = Some(FontRef {
        meta: &meta,
        slot: 1,
    });
    let mut batch = QuadBatch::with_capacity(16_384);
    let mut sink = WidgetEventSink::new();

    // Warm up once before measuring.
    tree.update(canvas, insets);
    emit_ui_pass(
        &tree,
        &theme,
        font,
        canvas,
        insets,
        UiPass::Base,
        &mut batch,
    );
    assert_eq!(tree.widgets().len(), MAX_UI_WIDGETS);
    assert_eq!(tree.widgets().dropped_widgets(), 0);
    assert_eq!(tree.widgets().dropped_texts(), 0);
    assert!(!batch.is_empty());

    // Measure hot loop: layout, emit_ui_pass, and hit-test across all 256 widgets.
    let before = support::begin();
    tree.update(canvas, insets);
    batch.clear();
    emit_ui_pass(
        &tree,
        &theme,
        font,
        canvas,
        insets,
        UiPass::Base,
        &mut batch,
    );
    for i in 0..MAX_UI_WIDGETS {
        let y = (i as f32) * 10.0 + 5.0;
        let down = TouchEvent {
            pointer_id: 1,
            x: 5.0,
            y,
            phase: TouchPhase::Down,
            timestamp_us: i as u64 * 16_000,
        };
        let up = TouchEvent {
            phase: TouchPhase::Up,
            ..down
        };
        sink.clear();
        let _ = tree.apply_touch(down, &mut sink);
        let _ = tree.apply_touch(up, &mut sink);
    }
    let after = support::end();

    assert_eq!(
        after - before,
        0,
        "256-widget/128-text hot loop allocated {} bytes",
        after - before
    );
}
