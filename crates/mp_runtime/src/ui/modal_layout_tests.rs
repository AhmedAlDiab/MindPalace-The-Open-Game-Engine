use super::*;
use crate::TouchPhase;
use crate::ui::{UiPass, UiTheme, WidgetEvent, emit_middle, emit_ui_pass};
use mp_render_2d::QuadBatch;
use mp_ui::{Align, Justify, Position};

fn doc(json: &str) -> UiDoc {
    serde_json::from_str(json).unwrap()
}

fn touch(x: f32, y: f32, phase: TouchPhase) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> UIRect {
    UIRect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn modal_card_wraps_centered_children_under_full_scrim() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":400,"height":300,"children":[
            {"type":"modal","open":true,"children":[
                {"type":"button","label":"A","width":160,"height":48},
                {"type":"button","label":"B","width":80,"height":120}
            ]}
        ]}}"#,
    ));
    tree.update([400.0, 300.0], SafeAreaInsets::ZERO);
    assert!(tree.has_open_modal());
    assert_eq!(tree.rect(1), Some(rect(0.0, 0.0, 400.0, 300.0)));
    let first = tree.rect(2).expect("first modal child");
    let second = tree.rect(3).expect("second modal child");
    assert_eq!(first, rect(120.0, 66.0, 160.0, 48.0));
    assert_eq!(second, rect(160.0, 114.0, 80.0, 120.0));
    let left = first.x.min(second.x);
    let top = first.y.min(second.y);
    let right = (first.x + first.width).max(second.x + second.width);
    let bottom = (first.y + first.height).max(second.y + second.height);
    let content = rect(left, top, right - left, bottom - top);
    let theme = UiTheme::DARK;
    let mut batch = QuadBatch::with_capacity(16);
    emit_middle(
        &tree,
        &theme,
        None,
        [400.0, 300.0],
        UiPass::Overlay,
        &mut batch,
    );
    let quads = batch.instances();
    assert_eq!(quads.len(), 4);
    let scrim = &quads[0];
    assert_eq!(scrim.uv_min_max, [200.0, 150.0, 0.0, 0.0]);
    assert_eq!(
        (scrim.model_matrix[12], scrim.model_matrix[13]),
        (200.0, 150.0)
    );
    let card = &quads[1];
    assert_eq!(
        card.uv_min_max,
        [
            content.width * 0.5 + theme.spacing,
            content.height * 0.5 + theme.spacing,
            0.0,
            0.0,
        ]
    );
    let content_center = content.center();
    assert_eq!(
        (card.model_matrix[12], card.model_matrix[13]),
        (content_center[0], content_center[1])
    );
    assert_eq!(card.model_matrix[12], 200.0);
    assert_eq!(card.model_matrix[13], 150.0);
    for (quad, child) in quads[2..].iter().zip([first, second]) {
        let center = child.center();
        assert_eq!(
            (quad.model_matrix[12], quad.model_matrix[13]),
            (center[0], center[1])
        );
    }
}

#[test]
fn root_stack_modal_overlay_leaves_hud_layout_and_base_quads_unchanged() {
    let mut plain = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"HUD","width":120,"height":48}
        ]}}"#));
    plain.update([400.0, 300.0], SafeAreaInsets::ZERO);
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"HUD","width":120,"height":48},
            {"type":"modal","open":true,"children":[
                {"type":"button","label":"OK","width":100,"height":50}
            ]}
        ]}}"#));
    tree.update([400.0, 300.0], SafeAreaInsets::ZERO);
    assert_eq!(plain.rect(0), Some(rect(0.0, 0.0, 400.0, 300.0)));
    assert_eq!(tree.rect(0), plain.rect(0));
    assert_eq!(tree.rect(1), plain.rect(1));
    assert_eq!(tree.rect(1), Some(rect(0.0, 0.0, 120.0, 48.0)));
    assert_eq!(tree.rect(2), Some(rect(0.0, 0.0, 400.0, 300.0)));
    let child = tree.rect(3).expect("modal child");
    assert_eq!(child, rect(150.0, 125.0, 100.0, 50.0));
    let modal = &tree.root().children[1];
    assert_eq!(modal.style.position, Position::Absolute);
    assert_eq!(modal.style.inset, [0.0; 4]);
    assert_eq!(modal.style.align_items, Align::Center);
    assert_eq!(modal.style.justify_content, Justify::Center);

    let theme = UiTheme::DARK;
    let mut plain_base = QuadBatch::with_capacity(8);
    let mut modal_base = QuadBatch::with_capacity(8);
    emit_ui_pass(
        &plain,
        &theme,
        None,
        [400.0, 300.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut plain_base,
    );
    emit_ui_pass(
        &tree,
        &theme,
        None,
        [400.0, 300.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut modal_base,
    );
    plain_base.build();
    modal_base.build();
    assert_eq!(plain_base.len(), 1);
    assert_eq!(modal_base.instances(), plain_base.instances());

    let backdrop = [10.0, 250.0];
    assert_eq!(tree.hit_map().hit(backdrop), None);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(backdrop[0], backdrop[1], TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(backdrop[0], backdrop[1], TouchPhase::Up), &mut sink));
    assert!(sink.is_empty());
    let inside = child.center();
    assert_eq!(tree.hit_map().hit(inside), Some(2));
    assert!(tree.apply_touch(touch(inside[0], inside[1], TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(inside[0], inside[1], TouchPhase::Up), &mut sink));
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 2 }]);
}

#[test]
fn empty_open_modal_emits_only_the_full_scrim() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":200,"height":100,"children":[
            {"type":"modal","open":true,"children":[]}
        ]}}"#,
    ));
    tree.update([200.0, 100.0], SafeAreaInsets::ZERO);
    let mut batch = QuadBatch::with_capacity(4);
    emit_middle(
        &tree,
        &UiTheme::DARK,
        None,
        [200.0, 100.0],
        UiPass::Overlay,
        &mut batch,
    );
    assert_eq!(batch.len(), 1);
    let scrim = &batch.instances()[0];
    assert_eq!(scrim.uv_min_max, [100.0, 50.0, 0.0, 0.0]);
    assert_eq!(
        (scrim.model_matrix[12], scrim.model_matrix[13]),
        (100.0, 50.0)
    );
}
