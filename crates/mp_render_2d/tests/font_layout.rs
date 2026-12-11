//! Layout gates for `layout_text_opts_into`: word wrap, character-break
//! fallback, ellipsis truncation, shrink-to-fit and overflow flags.

use std::collections::BTreeMap;

use mp_render_2d::{QuadInstance, TextLayoutOptions, layout_text_opts_into};
use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};

fn meta() -> MsdfFontMeta {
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
            (" ".to_string(), glyph(12.0, 0, 0)),
            (".".to_string(), glyph(10.0, 6, 6)),
        ]),
    }
}

fn layout(
    text: &str,
    opts: &TextLayoutOptions,
) -> (Vec<QuadInstance>, mp_render_2d::TextLayoutMetrics) {
    let mut out = Vec::new();
    let m = layout_text_opts_into(
        &meta(),
        1,
        text,
        [0.0, 0.0],
        48.0,
        [1.0; 4],
        0.0,
        opts,
        &mut out,
    );
    (out, m)
}

#[test]
fn word_wrap_breaks_at_word_boundaries() {
    let opts = TextLayoutOptions {
        max_width: Some(100.0),
        min_scale: 1.0,
        ..Default::default()
    };
    let (_, m) = layout("AA AA", &opts);
    assert_eq!(m.line_count, 2);
    assert!(!m.truncated && !m.overflowed);
    assert!(m.bounds[2] <= 100.0, "bounds {:?}", m.bounds);
}

#[test]
fn long_word_falls_back_to_character_breaks() {
    let opts = TextLayoutOptions {
        max_width: Some(100.0),
        min_scale: 1.0,
        ..Default::default()
    };
    let (out, m) = layout("AAAAAA", &opts);
    assert_eq!(m.line_count, 2, "3 glyphs per line");
    assert_eq!(out.len(), 6);
}

#[test]
fn height_cap_truncates_with_ellipsis() {
    let opts = TextLayoutOptions {
        max_height: Some(48.0),
        min_scale: 1.0,
        ..Default::default()
    };
    let (out, m) = layout("AA\nAA\nAA", &opts);
    assert!(m.truncated);
    assert_eq!(m.line_count, 1);
    assert_eq!(out.len(), 4, "one A dropped, three dots appended");
}

#[test]
fn shrink_to_fit_prefers_scaling_over_wrapping() {
    let opts = TextLayoutOptions {
        max_width: Some(60.0),
        min_scale: 0.5,
        ..Default::default()
    };
    let (_, m) = layout("AAAA", &opts);
    assert_eq!(m.line_count, 1);
    assert!(
        (m.applied_scale - 0.5).abs() < 0.01,
        "scale {}",
        m.applied_scale
    );
    assert!(!m.truncated && !m.overflowed);
}

#[test]
fn nowrap_overflow_is_flagged() {
    let opts = TextLayoutOptions {
        max_width: Some(60.0),
        wrap: false,
        ellipsis: false,
        min_scale: 1.0,
        ..Default::default()
    };
    let (out, m) = layout("AAAA", &opts);
    assert_eq!(out.len(), 4);
    assert!(m.overflowed);
    assert!(!m.truncated);
}

#[test]
fn nowrap_ellipsis_tracks_the_prefix_past_512_glyphs() {
    let opts = TextLayoutOptions {
        max_width: Some(200.0),
        wrap: false,
        min_scale: 1.0,
        ..Default::default()
    };
    let (out, metrics) = layout(&"A".repeat(600), &opts);
    assert!(metrics.truncated);
    assert!(metrics.bounds[2] <= 200.0 + 1e-4, "{:?}", metrics.bounds);
    assert_eq!(metrics.bounds[0], 0.0);
    assert_eq!(out.len(), 8, "five letters and three dots");
}

#[test]
fn nonpositive_min_scale_uses_the_default_floor() {
    for min_scale in [0.0, -1.0] {
        let opts = TextLayoutOptions {
            max_width: Some(30.0),
            min_scale,
            ..Default::default()
        };
        let (_, metrics) = layout("AAAA", &opts);
        assert_eq!(metrics.applied_scale, 0.5);
    }
}

#[test]
fn bounds_cover_single_glyph() {
    let (out, m) = layout("A", &TextLayoutOptions::default());
    assert_eq!(out.len(), 1);
    assert_eq!(m.line_count, 1);
    assert_eq!(m.bounds, [0.0, 0.0, 20.0, 30.0]);
}
