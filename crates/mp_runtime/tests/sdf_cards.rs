//! Tests for `UiTree` SDF rounded cards and drop shadows.

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_runtime::ui::{UiPass, UiTheme, UiTree, WidgetKind, emit_ui_pass};
use mp_schema::UiDoc;

#[test]
fn sdf_card_emits_rounded_shadowed_quad_and_is_not_hittable() {
    let shadowed_doc: UiDoc = serde_json::from_str(
        r#"{"root":{
            "type":"stack","width":300,"height":180,
            "fill":[0.15,0.18,0.24,1.0],
            "corner_radius":16.0,
            "border":[0.4,0.5,0.7,1.0],
            "border_width":2.0,
            "shadow_offset":[0.0,6.0],
            "shadow_feather":10.0,
            "shadow_strength":0.45
        }}"#,
    )
    .expect("shadowed card parses");
    let flat_doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","width":300,"height":180,"fill":[0.15,0.18,0.24,1.0]}}"#,
    )
    .expect("flat card parses");
    let plain_doc: UiDoc =
        serde_json::from_str(r#"{"root":{"type":"stack","width":300,"height":180}}"#)
            .expect("plain stack parses");

    let mut shadowed_tree = UiTree::from_doc(&shadowed_doc);
    shadowed_tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(shadowed_tree.widgets().len(), 1);
    assert_eq!(
        shadowed_tree.widgets().slot(0).unwrap().kind,
        WidgetKind::Panel
    );
    assert!(
        shadowed_tree.hit_map().is_empty(),
        "Panel must be render-only and excluded from HitMap"
    );

    let mut flat_tree = UiTree::from_doc(&flat_doc);
    flat_tree.update([400.0, 400.0], SafeAreaInsets::ZERO);

    let mut plain_tree = UiTree::from_doc(&plain_doc);
    plain_tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(
        plain_tree.widgets().len(),
        0,
        "plain Stack consumes 0 widget slots"
    );

    let theme = UiTheme::default();
    let mut batch_shadow = QuadBatch::with_capacity(8);
    emit_ui_pass(
        &shadowed_tree,
        &theme,
        None,
        [400.0, 400.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut batch_shadow,
    );
    let mut batch_flat = QuadBatch::with_capacity(8);
    emit_ui_pass(
        &flat_tree,
        &theme,
        None,
        [400.0, 400.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut batch_flat,
    );
    let mut batch_plain = QuadBatch::with_capacity(8);
    emit_ui_pass(
        &plain_tree,
        &theme,
        None,
        [400.0, 400.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut batch_plain,
    );

    assert_eq!(batch_shadow.len(), 1);
    assert_eq!(batch_flat.len(), 1);
    assert_eq!(batch_plain.len(), 0);
    assert_ne!(
        batch_shadow.instances()[0].color_rgba,
        [0.0; 4],
        "shadowed card must emit visible fill"
    );
    assert_ne!(
        batch_shadow.instances()[0].params,
        batch_flat.instances()[0].params,
        "shadowed rounded card must differ from flat card"
    );
}
