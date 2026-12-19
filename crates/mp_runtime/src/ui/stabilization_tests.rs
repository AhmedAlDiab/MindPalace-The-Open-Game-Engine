use super::*;
use crate::ui::{FontRef, UiPass, UiTheme, emit_ui_pass, middle_passes};
use mp_render_2d::QuadBatch;
fn tree(root: &str) -> UiTree {
    let mut t = UiTree::from_doc(&doc(&format!(r#"{{"root":{root}}}"#)));
    t.update([400.; 2], SafeAreaInsets::ZERO);
    t
}
fn batch(t: &UiTree, p: UiPass) -> QuadBatch {
    let mut b = QuadBatch::new();
    let meta = test_font();
    emit_ui_pass(
        t,
        &UiTheme::DARK,
        Some(FontRef {
            meta: &meta,
            slot: 1,
        }),
        [400.; 2],
        SafeAreaInsets::ZERO,
        p,
        &mut b,
    );
    b.build();
    b
}
fn modal() -> UiTree {
    tree(
        r#"{"type":"modal","open":true,"children":[{"type":"scroll","height":80,"width":200,"children":[{"type":"button","label":"A","width":180,"height":120}]}]}"#,
    )
}
#[test]
fn modal_scroll_content_is_emitted_once_and_clipped() {
    let t = modal();
    assert_eq!(
        middle_passes(&t).collect::<Vec<_>>(),
        [UiPass::Overlay, UiPass::Scroll(1)]
    );
    assert_eq!(batch(&t, UiPass::Overlay).len(), 3); // scrim, card, scroll plate
    assert_eq!(batch(&t, UiPass::Scroll(1)).len(), 2);
    assert_eq!(t.scroll_clip(1).unwrap().height, 80.);
}
#[test]
fn closed_modal_scroll_content_is_never_emitted() {
    let mut t = modal();
    t.handle_back(&mut WidgetEventSink::new());
    for p in middle_passes(&t) {
        assert!(batch(&t, p).is_empty());
    }
}
#[test]
fn overlay_toasts_render_after_modal_children() {
    let mut t = tree(
        r#"{"type":"modal","open":true,"children":[{"type":"button","label":"A","width":180,"height":120}]}"#,
    );
    let n = batch(&t, UiPass::Overlay).len();
    t.toasts_mut().push("A", 3.);
    let b = batch(&t, UiPass::Overlay);
    assert!(n >= 4 && b.len() > n);
    assert!(b.instances()[n - 1].z_layer() < b.instances()[n].z_layer());
}
#[test]
fn omitted_scroll_dimensions_remain_auto() {
    let t = tree(r#"{"type":"scroll"}"#);
    assert_eq!((t.root().style.width, t.root().style.height), (None, None));
}
#[test]
fn automatic_row_children_receive_positive_width() {
    let t = tree(
        r#"{"type":"stack","direction":"row","children":[{"type":"button","label":"A"},{"type":"button","label":"B"},{"type":"button","label":"C","width":100}]}"#,
    );
    assert_eq!(t.rect(1).unwrap().width, 150.);
    assert_eq!(t.rect(2).unwrap().width, 150.);
}
#[test]
fn image_omitted_dimensions_still_resolve_from_frame() {
    let t = tree(r#"{"type":"image","sprite":"a"}"#);
    assert_eq!(
        (t.root().style.width, t.root().style.height),
        (Some(0.), Some(0.))
    );
}
#[test]
fn authored_text_size_controls_glyph_geometry() {
    let t = tree(
        r#"{"type":"stack","children":[{"type":"text","text":"A","size":20,"height":80},{"type":"text","text":"A","size":40,"height":80}]}"#,
    );
    let b = batch(&t, UiPass::Base);
    assert_eq!(
        b.instances()[1].model_matrix[0],
        2. * b.instances()[0].model_matrix[0]
    );
}
#[test]
fn modal_inside_scroll_detaches_hit_targets_and_inner_scroll_clip() {
    let t = tree(
        r#"{"type":"scroll","height":30,"children":[{"type":"modal","open":true,"children":[{"type":"scroll","height":80,"width":200,"children":[{"type":"button","label":"A","width":180,"height":120}]}]}]}"#,
    );
    assert_eq!(t.scroll_clip(2).unwrap().height, 80.);
}
#[test]
fn dismissed_captured_widget_cancels_instead_of_clicking() {
    let mut t = tree(r#"{"type":"button","label":"Go","width":120,"height":48}"#);
    let mut sink = WidgetEventSink::new();
    let down = TouchEvent {
        pointer_id: 1,
        x: 20.,
        y: 20.,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    };
    assert!(t.apply_touch(down, &mut sink));
    // Simulate widget disappearing from hit map before pointer release.
    t.hit.clear();
    let up = TouchEvent {
        phase: TouchPhase::Up,
        timestamp_us: 16_000,
        ..down
    };
    assert!(t.apply_touch(up, &mut sink));
    assert!(
        sink.iter().next().is_none(),
        "dismissed captured widget must cancel, never click"
    );
}
