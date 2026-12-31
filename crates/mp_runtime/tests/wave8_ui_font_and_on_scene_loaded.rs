//! Wave 8 regression tests for `ui.theme.font` auto-loading and `GamePlugin::on_scene_loaded`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use mp_core::StableId;
use mp_platform::AssetSource;
use mp_render_2d::QuadBatch;
use mp_runtime::prelude::*;
use mp_runtime::ui::{UiPass, emit_middle, ui_style_for};
use mp_schema::validate_scene;

struct MapAssets(BTreeMap<String, Vec<u8>>);

impl AssetSource for MapAssets {
    fn read_bytes(&self, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        let key = path.to_string_lossy().replace('\\', "/");
        self.0
            .get(&key)
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, key))
    }
}

fn minimal_font_json() -> &'static str {
    r#"{
        "version": 1,
        "image": "fonts/ui.rgba",
        "width": 64,
        "height": 64,
        "size": 32.0,
        "px_range": 4.0,
        "line_height": 38.0,
        "glyphs": {
            "A": {
                "x": 0,
                "y": 0,
                "w": 16,
                "h": 16,
                "offset_x": 0.0,
                "offset_y": 0.0,
                "advance": 18.0
            }
        }
    }"#
}

#[test]
fn ui_only_scene_with_theme_font_loads_font_and_emits_glyph_quads() {
    let scene_json = r#"{
        "version": 1,
        "name": "ui-font-only",
        "canvas": { "width": 400, "height": 400, "background": [0.0, 0.0, 0.0, 1.0] },
        "ui": {
            "theme": { "font": "fonts/ui.msdf.json" },
            "root": {
                "type": "stack",
                "direction": "column",
                "width": 400,
                "height": 400,
                "children": [
                    { "type": "text", "name": "lbl", "text": "A", "size": 24.0 }
                ]
            }
        },
        "root_entities": []
    }"#;
    let scene = validate_scene("ui.scene.json", scene_json).expect("valid scene");
    let mut files = BTreeMap::new();
    files.insert(
        "fonts/ui.msdf.json".to_owned(),
        minimal_font_json().as_bytes().to_vec(),
    );
    let mut app = GameApp::from_scene_with_source(
        scene,
        1,
        Arc::new(MapAssets(files)),
        PathBuf::from("ui.scene.json"),
    )
    .expect("app loads");
    let (_, font) = ui_style_for(&app);
    assert!(
        font.is_some(),
        "ui.theme.font must auto-load without TextMsdf entities"
    );
    let mut tree = None;
    app.present_headless_ui(&mut tree);
    let tree = tree.expect("ui tree built");
    let (theme, font) = ui_style_for(&app);
    let mut batch = QuadBatch::with_capacity(16);
    emit_middle(
        &tree,
        &theme,
        font,
        [400.0, 400.0],
        UiPass::Base,
        &mut batch,
    );
    assert!(
        !batch.is_empty(),
        "expected glyph quads from auto-loaded ui.theme.font"
    );
}

#[derive(Default)]
struct MutateTilemapPlugin;

impl GamePlugin for MutateTilemapPlugin {
    fn register(&self, _app: &mut GameApp) {}

    fn on_scene_loaded(&self, app: &mut GameApp) {
        assert!(app.set_tile(StableId(1), 0, 0, 'W'));
    }
}

#[test]
fn on_scene_loaded_tilemap_mutation_persists_at_tick_0_and_1() {
    let scene_json = r#"{
        "version": 1,
        "name": "tilemap-hook",
        "canvas": { "width": 160, "height": 120, "background": [0.0, 0.0, 0.0, 1.0] },
        "root_entities": [{
            "id": 1,
            "name": "map",
            "components": {
                "Transform": { "x": 0.0, "y": 0.0, "scale_x": 1.0, "scale_y": 1.0 },
                "Tilemap": {
                    "tile_size": [16, 16],
                    "z_layer": 1.0,
                    "legend": {
                        "W": { "color": [1.0, 0.0, 0.0, 1.0], "solid": true, "tag": 42 },
                        "F": { "color": [0.0, 0.0, 1.0, 1.0], "solid": false, "tag": 1 }
                    },
                    "rows": ["FF", "FF"]
                }
            }
        }]
    }"#;
    let scene = validate_scene("map.scene.json", scene_json).expect("valid scene");
    let mut app =
        GameApp::from_scene_with_plugin(scene, 7, &MutateTilemapPlugin).expect("app loads");
    assert_eq!(app.tilemap_tag_at(StableId(1), 0, 0), Some(42));

    let _ = mp_runtime::replay::run_replay_with_ui(&mut app, None, 1);
    assert_eq!(app.tilemap_tag_at(StableId(1), 0, 0), Some(42));
}
