use super::*;
use crate::{TouchPhase, WidgetEvent};
use mp_ui::UIStyle;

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

#[test]
fn update_fills_the_cached_layout() {
    let mut tree = UiTree::new(UINode::with_children(
        UIStyle::row().with_padding([10.0, 20.0, 10.0, 20.0]),
        vec![UINode::leaf(30.0, 30.0)],
    ));
    tree.update([200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 2);
    assert_eq!(tree.rect(1).map(|rect| rect.x), Some(10.0));
}

#[test]
fn set_root_changes_the_result() {
    let mut tree = UiTree::empty();
    tree.set_root(UINode::leaf(20.0, 20.0));
    tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 1);
    tree.set_root(UINode::with_children(
        UIStyle::column(),
        vec![UINode::leaf(10.0, 10.0)],
    ));
    tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 2);
}

#[test]
fn a_button_tap_emits_one_click() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.widgets().len(), 1);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Up), &mut sink));
    assert!(matches!(sink.get(0), Some(WidgetEvent::Click { .. })));
}

#[test]
fn taps_outside_widgets_are_not_consumed() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let mut sink = WidgetEventSink::new();
    assert!(!tree.apply_touch(touch(150.0, 150.0, TouchPhase::Down), &mut sink));
}

#[test]
fn modal_backdrop_blocks_the_button_behind_it() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":400,"height":400,"children":[
                {"type":"button","label":"Behind","width":200,"height":100},
                {"type":"modal","open":true,"children":[
                    {"type":"button","label":"Inside","width":100,"height":50}
                ]}
            ]}}"#,
    ));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert!(tree.has_open_modal());
    let inside = tree.widgets().widget_for_node(3).unwrap();
    let inside_rect = tree.rect(3).expect("centered modal child rect");
    assert_eq!(inside_rect.x, 150.0);
    assert_eq!(inside_rect.y, 175.0);
    assert_eq!(inside_rect.width, 100.0);
    assert_eq!(inside_rect.height, 50.0);
    // Layer-0 targets are pruned while the modal is open, so the backdrop can
    // never resolve to the button behind it.
    assert_eq!(tree.hit_map().hit([10.0, 10.0]), None);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Up), &mut sink));
    assert!(
        sink.is_empty(),
        "backdrop tap must not click the scene button"
    );
    // Inside the centered modal child stays reachable and outranks the
    // container that was pushed before it.
    let point = inside_rect.center();
    assert!(tree.apply_touch(touch(point[0], point[1], TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(point[0], point[1], TouchPhase::Up), &mut sink));
    assert_eq!(sink.len(), 1);
    assert!(matches!(
        sink.get(0),
        Some(WidgetEvent::Click { widget }) if widget == inside
    ));
}

#[test]
fn modal_blocks_the_scene_and_back_closes_it() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"Play","width":200,"height":100},
                {"type":"modal","open":true,"children":[
                    {"type":"button","label":"Close","width":400,"height":400}
                ]}
            ]}}"#));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert!(tree.has_open_modal());
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Down), &mut sink));
    assert!(sink.is_empty());
    assert!(tree.handle_back(&mut sink));
    assert!(!tree.has_open_modal());
    assert!(matches!(
        sink.get(0),
        Some(WidgetEvent::ModalDismissed { .. })
    ));
    assert!(!tree.handle_back(&mut sink));
}

#[test]
fn closed_modal_neither_renders_nor_hits_and_can_be_reopened() {
    use crate::ui::{UiPass, UiTheme, emit_ui_pass};
    use mp_render_2d::QuadBatch;
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"modal","open":false,
        "children":[{"type":"button","label":"OK","width":100,"height":50}]}}"#));
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let point = tree.rect(1).expect("centered modal child rect").center();
    assert_eq!(point, [100.0, 100.0]);
    let mut batch = QuadBatch::new();
    for pass in [UiPass::Base, UiPass::Overlay] {
        batch.clear();
        emit_ui_pass(
            &tree,
            &UiTheme::DARK,
            None,
            [200.0; 2],
            SafeAreaInsets::ZERO,
            pass,
            &mut batch,
        );
        assert!(batch.is_empty());
    }
    assert_eq!(tree.hit_map().hit(point), None);
    tree.widgets_mut().open_modal(0);
    tree.rebuild_hit();
    assert_eq!(tree.hit_map().hit(point), Some(1));
    emit_ui_pass(
        &tree,
        &UiTheme::DARK,
        None,
        [200.0; 2],
        SafeAreaInsets::ZERO,
        UiPass::Overlay,
        &mut batch,
    );
    assert_eq!(batch.len(), 3);
    batch.clear();
    let mut sink = WidgetEventSink::new();
    assert!(tree.handle_back(&mut sink));
    assert_eq!(tree.hit_map().hit(point), None);
    emit_ui_pass(
        &tree,
        &UiTheme::DARK,
        None,
        [200.0; 2],
        SafeAreaInsets::ZERO,
        UiPass::Overlay,
        &mut batch,
    );
    assert!(batch.is_empty());
}

#[test]
fn scrolled_button_uses_its_visible_rectangle_for_clicks() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"scroll","width":200,"height":200,"max_offset":100,
        "children":[{"type":"stack","width":200,"height":400,"padding":[0,100,0,0],"children":[
            {"type":"button","label":"OK","width":100,"height":50}]}]}}"#,
    ));
    tree.update([400.0; 2], SafeAreaInsets::ZERO);
    tree.widgets_mut().slot_mut(0).unwrap().scroll.offset = 60.0;
    tree.rebuild_hit();
    let rect = tree.rect(2).unwrap();
    let point = [rect.x + 10.0, rect.y - 60.0 + 10.0];
    let target = tree.hit_map().hit_target(point).unwrap();
    assert_eq!(target.widget, 1);
    assert_eq!(target.rect.y, rect.y - 60.0);
    let mut sink = WidgetEventSink::new();
    tree.apply_touch(touch(point[0], point[1], TouchPhase::Down), &mut sink);
    tree.apply_touch(touch(point[0], point[1], TouchPhase::Up), &mut sink);
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 1 }]);
}

#[test]
fn nested_scroll_offsets_accumulate_for_button_hits() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"scroll","width":200,"height":250,"max_offset":100,
        "children":[{"type":"stack","width":200,"height":500,"padding":[0,100,0,0],"children":[
            {"type":"scroll","width":180,"height":200,"max_offset":100,"children":[
                {"type":"stack","width":180,"height":400,"padding":[0,80,0,0],"children":[
                    {"type":"button","label":"OK","width":100,"height":50}]}]}]}]}}"#,
    ));
    tree.update([500.0; 2], SafeAreaInsets::ZERO);
    tree.widgets_mut().slot_mut(0).unwrap().scroll.offset = 60.0;
    tree.widgets_mut().slot_mut(1).unwrap().scroll.offset = 30.0;
    tree.rebuild_hit();
    let raw = tree.rect(4).unwrap();
    let point = [raw.x + 10.0, raw.y - 90.0 + 10.0];
    let target = tree.hit_map().hit_target(point).unwrap();
    assert_eq!(target.widget, 2);
    assert_eq!(target.rect.y, raw.y - 90.0);
    let mut sink = WidgetEventSink::new();
    tree.apply_touch(touch(point[0], point[1], TouchPhase::Down), &mut sink);
    tree.apply_touch(touch(point[0], point[1], TouchPhase::Up), &mut sink);
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 2 }]);
}

#[test]
fn nested_scroll_clip_intersects_parent_after_parent_offset() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"scroll","width":200,"height":100,"max_offset":100,"children":[{"type":"stack","width":200,"height":300,"padding":[0,80,0,0],"children":[{"type":"scroll","width":180,"height":100,"children":[{"type":"button","width":100,"height":40,"label":"A"}]}]}]}}"#,
    ));
    tree.update([300.; 2], SafeAreaInsets::ZERO);
    tree.widgets_mut().slot_mut(0).unwrap().scroll.offset = 50.;
    tree.rebuild_hit();
    let clip = tree.scroll_clip(1).unwrap();
    assert_eq!((clip.y, clip.height), (30., 70.));
}

#[test]
fn omitted_text_button_and_scroll_widths_stretch_but_image_keeps_frame_sentinel() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":240,"height":300,"children":[{"type":"text","text":"hello","height":24},{"type":"button","label":"OK","height":40},{"type":"scroll","height":80}]}}"#,
    ));
    tree.update([240., 300.], SafeAreaInsets::ZERO);
    for index in 1..=3 {
        assert_eq!(tree.rect(index).unwrap().width, 240.);
    }
    let image = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":240,"height":100,"children":[{"type":"image","sprite":"x"}]}}"#,
    ));
    assert_eq!(image.root().children[0].style.width, Some(0.));
}

#[test]
fn ui_batch_draw_order_precedes_atlas_sorting() {
    use crate::ui::{FontRef, UiPass, UiTheme, emit_ui_pass};
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":100,"height":100,"children":[{"type":"image","sprite":"x","width":20,"height":20},{"type":"button","label":"A","width":80,"height":40}]}}"#,
    ));
    tree.update([100.; 2], SafeAreaInsets::ZERO);
    let image = &mut tree.widgets_mut().slot_mut(0).unwrap().image;
    image.resolved = true;
    image.slot = 8;
    image.uv = [0., 0., 1., 1.];
    image.size = [16., 16.];
    let font = test_font();
    let mut batch = mp_render_2d::QuadBatch::with_capacity(32);
    emit_ui_pass(
        &tree,
        &UiTheme::DARK,
        Some(FontRef {
            meta: &font,
            slot: 9,
        }),
        [100.; 2],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut batch,
    );
    batch.build();
    let sprite = batch
        .instances()
        .iter()
        .find(|quad| quad.mode() == mp_render_2d::QUAD_MODE_SPRITE)
        .unwrap();
    let label = batch
        .instances()
        .iter()
        .find(|quad| quad.mode() == mp_render_2d::QUAD_MODE_MSDF)
        .unwrap();
    assert!(
        sprite.z_layer() < label.z_layer(),
        "later text must composite over an earlier sprite regardless of atlas id"
    );
    assert!(
        batch
            .instances()
            .windows(2)
            .all(|pair| pair[0].z_layer() <= pair[1].z_layer())
    );
}

fn test_font() -> mp_schema::assets::MsdfFontMeta {
    use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};
    use std::collections::BTreeMap;
    MsdfFontMeta {
        version: 1,
        image: "font.rgba".into(),
        width: 8,
        height: 8,
        size: 8.,
        px_range: 2.,
        line_height: 8.,
        glyphs: BTreeMap::from([(
            "A".to_owned(),
            MsdfGlyph {
                x: 0,
                y: 0,
                w: 4,
                h: 4,
                advance: 5.,
                offset_x: 0.,
                offset_y: 0.,
            },
        )]),
    }
}

#[test]
fn child_drag_scrolls_and_retains_pointer_outside_ui_without_clicking() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"scroll","width":200,"height":200,"max_offset":100,
        "children":[{"type":"button","label":"OK","width":100,"height":50}]}}"#,
    ));
    tree.update([400.0; 2], SafeAreaInsets::ZERO);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(10.0, 40.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(10.0, 20.0, TouchPhase::Move), &mut sink));
    assert_eq!(tree.widgets().scroll_offset(0), 20.0);
    assert!(tree.apply_touch(touch(500.0, -40.0, TouchPhase::Move), &mut sink));
    assert_eq!(tree.widgets().scroll_offset(0), 80.0);
    assert!(tree.apply_touch(touch(500.0, -40.0, TouchPhase::Up), &mut sink));
    assert!(!tree.widgets().slot(0).unwrap().scroll.dragging);
    assert!(
        !sink
            .as_slice()
            .iter()
            .any(|e| matches!(e, WidgetEvent::Click { .. }))
    );
    assert!(!tree.apply_touch(touch(500.0, -40.0, TouchPhase::Move), &mut sink));
}

#[path = "stabilization_tests.rs"]
mod stabilization;
