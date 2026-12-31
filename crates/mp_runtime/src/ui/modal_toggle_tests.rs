use crate::ui::{UiPass, UiTheme, UiTree, emit_middle};
use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_schema::UiDoc;

fn modal_doc(initially_open: bool) -> UiDoc {
    serde_json::from_str(&format!(
        r#"{{
  "root": {{
    "type": "stack",
    "direction": "column",
    "width": 400,
    "height": 400,
    "children": [
      {{ "type": "button", "name": "bg_btn", "label": "BG", "width": 120, "height": 48 }},
      {{
        "type": "modal",
        "name": "pause_modal",
        "open": {initially_open},
        "children": [
          {{ "type": "button", "name": "resume_btn", "label": "Resume", "width": 160, "height": 48 }}
        ]
      }}
    ]
  }}
}}"#
    ))
    .expect("valid modal UI doc")
}

fn emit_overlay_quads(tree: &UiTree) -> usize {
    let mut batch = QuadBatch::with_capacity(64);
    emit_middle(
        tree,
        &UiTheme::default(),
        None,
        [400.0, 400.0],
        UiPass::Overlay,
        &mut batch,
    );
    batch.len()
}

#[test]
fn modal_toggled_open_from_false_emits_same_overlay_quads_as_initially_open() {
    let mut open_tree = UiTree::from_doc(&modal_doc(true));
    open_tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let expected = emit_overlay_quads(&open_tree);
    assert!(
        expected >= 3,
        "expected scrim + card + child button quads, got {expected}"
    );

    let mut toggled = UiTree::from_doc(&modal_doc(false));
    toggled.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(emit_overlay_quads(&toggled), 0);

    assert!(toggled.set_modal_open("pause_modal", true));
    let modal_id = toggled.widget_by_name("pause_modal").expect("modal id");
    assert!(toggled.widgets().modal_is_open(modal_id));
    assert_eq!(emit_overlay_quads(&toggled), expected);
}

#[test]
fn modal_reopened_after_close_emits_backdrop_and_children() {
    let mut tree = UiTree::from_doc(&modal_doc(true));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let initial = emit_overlay_quads(&tree);
    assert!(initial >= 3);

    assert!(tree.set_modal_open("pause_modal", false));
    assert_eq!(emit_overlay_quads(&tree), 0);

    assert!(tree.set_modal_open("pause_modal", true));
    assert_eq!(emit_overlay_quads(&tree), initial);
}
