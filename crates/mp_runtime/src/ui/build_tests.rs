//! Unit tests for `ui::build` widget naming and slot construction.

use mp_schema::UiDoc;

use crate::ui::UiTree;

#[test]
fn named_button_and_other_widgets_populate_slot_name() {
    let doc: UiDoc = serde_json::from_str(
        r#"{
            "root": {
                "type": "stack",
                "name": "root_panel",
                "fill": [0.1, 0.1, 0.1, 1.0],
                "children": [
                    { "type": "button", "name": "btn_start", "label": "Start" },
                    { "type": "toggle", "name": "tgl_audio", "label": "Audio" },
                    { "type": "slider", "name": "sld_vol", "value": 0.5 },
                    { "type": "progress_bar", "name": "bar_hp", "value": 0.8 },
                    { "type": "gauge", "name": "gag_rpm", "value": 0.3 },
                    { "type": "badge", "name": "bdg_new", "label": "NEW" },
                    { "type": "radial_dial", "name": "dial_pan", "value": 0.2 }
                ]
            }
        }"#,
    )
    .unwrap();
    let tree = UiTree::from_doc(&doc);
    for expected in [
        "root_panel",
        "btn_start",
        "tgl_audio",
        "sld_vol",
        "bar_hp",
        "gag_rpm",
        "bdg_new",
        "dial_pan",
    ] {
        let id = (0..tree.widgets().len() as u16)
            .find(|&id| tree.widgets().name_for_widget(id) == Some(expected))
            .unwrap_or_else(|| panic!("missing widget id for {expected}"));
        let slot = tree
            .widgets()
            .slot(id)
            .unwrap_or_else(|| panic!("missing widget slot for {expected}"));
        assert_eq!(slot.name.as_str(), expected, "slot.name mismatch");
    }
}
