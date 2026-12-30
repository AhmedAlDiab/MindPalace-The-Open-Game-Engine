use std::collections::BTreeMap;

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};
use mp_schema::{TextDef, UiDoc, WidgetDef};

use super::{FontRef, UiPass, emit_ui_pass};
use crate::ui::{UiTheme, UiTree};

fn test_font() -> MsdfFontMeta {
    let mut glyphs = BTreeMap::new();
    for ch in ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', '.'] {
        glyphs.insert(
            ch.to_string(),
            MsdfGlyph {
                x: 0,
                y: 0,
                w: 16,
                h: 24,
                advance: 18.0,
                offset_x: 0.0,
                offset_y: -20.0,
            },
        );
    }
    glyphs.insert(
        " ".to_owned(),
        MsdfGlyph {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            advance: 10.0,
            offset_x: 0.0,
            offset_y: 0.0,
        },
    );
    MsdfFontMeta {
        version: 1,
        image: "font.msdf.rgba".to_owned(),
        width: 32,
        height: 32,
        size: 32.0,
        px_range: 4.0,
        line_height: 36.0,
        glyphs,
    }
}

fn emit_text_quad_ys(wrap: bool) -> Vec<f32> {
    let def = WidgetDef::Text(TextDef {
        name: Some("lbl".to_owned()),
        text: "AAAA BBBB CCCC DDDD".to_owned(),
        size: 24.0,
        width: Some(120.0),
        height: Some(120.0),
        wrap,
    });
    let mut tree = UiTree::from_doc(&UiDoc {
        root: def,
        theme: None,
    });
    tree.update([120.0, 120.0], SafeAreaInsets::default());
    let theme = UiTheme::default();
    let font = test_font();
    let mut batch = QuadBatch::with_capacity(64);
    emit_ui_pass(
        &tree,
        &theme,
        Some(FontRef {
            meta: &font,
            slot: 1,
        }),
        [120.0, 120.0],
        SafeAreaInsets::default(),
        UiPass::Base,
        &mut batch,
    );
    let mut ys: Vec<f32> = batch
        .instances()
        .iter()
        .map(|q| (q.model_matrix[13] * 10.0).round() / 10.0)
        .collect();
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup();
    ys
}

#[test]
fn text_def_wrap_emits_multiple_baselines_while_unwrapped_stays_single_line() {
    let wrapped_ys = emit_text_quad_ys(true);
    let single_ys = emit_text_quad_ys(false);
    assert!(
        wrapped_ys.len() >= 2,
        "expected wrapped text to emit multiple Y baselines, got {wrapped_ys:?}"
    );
    assert_eq!(
        single_ys.len(),
        1,
        "expected unwrapped text to remain single-line, got {single_ys:?}"
    );
}
