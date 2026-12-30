//! Unit tests for exclusive modals, click_ui_widget, measure_text, named UI fonts, and scene-path loading.

use std::io;
use std::path::Path;
use std::sync::Arc;

use mp_platform::AssetSource;
use mp_schema::Scene;

use crate::ui::{WidgetEvent, ui_style_for};
use crate::{DeclarativePlugin, GameApp};

fn two_modal_scene() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "exclusive-modals",
            "canvas": { "width": 360, "height": 640 },
            "ui": {
                "root": {
                    "type": "stack",
                    "children": [
                        { "type": "button", "name": "btn_play", "label": "Play" },
                        { "type": "modal", "name": "modal_a", "open": false, "children": [] },
                        { "type": "modal", "name": "modal_b", "open": false, "children": [] }
                    ]
                }
            }
        }"#,
    )
    .expect("scene")
}

#[test]
fn exclusive_modals_close_previous_while_default_allows_stacking() {
    let mut stacked = GameApp::from_scene(two_modal_scene(), 1).expect("app");
    assert!(!stacked.exclusive_modals());
    let mut tree = None;
    stacked.present_headless_ui(&mut tree);
    let ma = tree.as_ref().unwrap().widget_by_name("modal_a").unwrap();
    let mb = tree.as_ref().unwrap().widget_by_name("modal_b").unwrap();

    stacked.ui_open_modal("modal_a");
    stacked.present_headless_ui(&mut tree);
    stacked.ui_open_modal("modal_b");
    stacked.present_headless_ui(&mut tree);
    assert!(tree.as_ref().unwrap().widgets().modal_is_open(ma));
    assert!(tree.as_ref().unwrap().widgets().modal_is_open(mb));

    let mut excl = GameApp::from_scene(two_modal_scene(), 1).expect("app");
    excl.set_exclusive_modals(true);
    assert!(excl.exclusive_modals());
    let mut etree = None;
    excl.present_headless_ui(&mut etree);
    let ema = etree.as_ref().unwrap().widget_by_name("modal_a").unwrap();
    let emb = etree.as_ref().unwrap().widget_by_name("modal_b").unwrap();

    excl.ui_open_modal("modal_a");
    excl.present_headless_ui(&mut etree);
    assert!(etree.as_ref().unwrap().widgets().modal_is_open(ema));
    excl.ui_open_modal("modal_b");
    excl.present_headless_ui(&mut etree);
    assert!(!etree.as_ref().unwrap().widgets().modal_is_open(ema));
    assert!(etree.as_ref().unwrap().widgets().modal_is_open(emb));
}

#[test]
fn click_ui_widget_pushes_event_for_known_widget_and_rejects_unknown() {
    let mut app = GameApp::from_scene(two_modal_scene(), 1).expect("app");
    let play_id = app.ui_widget_id("btn_play").expect("btn_play id");
    assert!(!app.click_ui_widget("does_not_exist"));
    assert!(app.click_ui_widget("btn_play"));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: play_id }]);
}

struct MultiFontSource {
    scene_json: String,
}

impl AssetSource for MultiFontSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let name = path.to_string_lossy();
        if name.ends_with("level2.scene.json") {
            return Ok(self.scene_json.as_bytes().to_vec());
        }
        if name.ends_with("alpha.msdf.json") {
            return Ok(br#"{"image":"a.rgba","width":64,"height":64,"size":32.0,"px_range":4.0,"line_height":36.0,"glyphs":{"A":{"x":0,"y":0,"w":10,"h":10,"advance":10.0}}}"#.to_vec());
        }
        if name.ends_with("display.msdf.json") {
            return Ok(br#"{"image":"d.rgba","width":64,"height":64,"size":32.0,"px_range":4.0,"line_height":40.0,"glyphs":{"A":{"x":0,"y":0,"w":20,"h":20,"advance":20.0}}}"#.to_vec());
        }
        Err(io::Error::new(io::ErrorKind::NotFound, "missing"))
    }
}

#[test]
fn measure_text_named_ui_font_and_from_scene_path_with_plugin_work() {
    let scene_json = r#"{
        "version": 1,
        "name": "level2",
        "canvas": { "width": 320, "height": 240 },
        "root_entities": [
            { "id": 1, "components": { "Transform": {}, "TextMsdf": { "font": "fonts/alpha.msdf.json", "text": "A" } } },
            { "id": 2, "components": { "Transform": {}, "TextMsdf": { "font": "fonts/display.msdf.json", "text": "A" } } }
        ],
        "ui": {
            "theme": { "font": "fonts/display.msdf.json" },
            "root": { "type": "text", "text": "Hi" }
        }
    }"#;
    let source = Arc::new(MultiFontSource {
        scene_json: scene_json.to_owned(),
    });
    let app = GameApp::from_scene_path_with_plugin(
        "scenes/level2.scene.json",
        9,
        source,
        &DeclarativePlugin,
    )
    .expect("from_scene_path_with_plugin");

    assert_eq!(app.measure_text("AA", 32.0, None), Some([20.0, 36.0]));
    assert_eq!(
        app.measure_text_with_font("fonts/display.msdf.json", "AA", 32.0, None),
        Some([40.0, 40.0])
    );
    assert_eq!(
        app.measure_text_with_font("fonts/missing.msdf.json", "AA", 32.0, None),
        None
    );

    let (_theme, font) = ui_style_for(&app);
    let font = font.expect("resolved UI font");
    assert_eq!(font.meta.line_height, 40.0);
}
