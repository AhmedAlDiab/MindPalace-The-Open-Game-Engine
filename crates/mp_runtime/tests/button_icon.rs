//! Tests for scene-rendered icons inside `Button` widgets.

use std::path::Path;
use std::sync::Arc;

use mp_platform::{AssetSource, SafeAreaInsets};
use mp_render_2d::{QUAD_MODE_SPRITE, QuadBatch};
use mp_runtime::GameApp;
use mp_runtime::ui::{UiPass, UiTheme, WidgetKind, emit_ui_pass, ui_tree_for};
use mp_schema::{Canvas, Components, EntityDef, Scene, SpriteRenderer, UiDoc};

struct IconAssets;

impl AssetSource for IconAssets {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        if path.to_string_lossy().ends_with("ui.atlas.json") {
            Ok(br#"{"version":1,"image":"ui.rgba","width":64,"height":64,
                "frames":{"play":{"x":0,"y":0,"w":32,"h":32}}}"#
                .to_vec())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                path.to_string_lossy().into_owned(),
            ))
        }
    }
}

#[test]
fn labelled_button_with_icon_emits_plate_and_sprite_quad_and_keeps_hit_target() {
    let ui: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","width":400,"height":200,"children":[
            {"type":"button","name":"play_btn","label":"Play","width":240,"height":96,
             "icon":"play","icon_atlas":"ui.atlas.json","icon_size":40,"icon_tint":[1,1,1,1]}]}}"#,
    )
    .expect("icon button ui parses");
    let scene = Scene {
        version: 1,
        name: "icon_btn".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 400,
            height: 200,
            background: [0.0; 4],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: None,
            components: Components {
                sprite_renderer: Some(SpriteRenderer {
                    atlas: "ui.atlas.json".into(),
                    frame: "play".into(),
                    color: [1.0; 4],
                    z_layer: 0.0,
                }),
                ..Components::default()
            },
        }],
        ui: Some(ui),
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    let app = GameApp::from_scene_with_source(scene, 1, Arc::new(IconAssets), "scenes/icon.json")
        .expect("app builds");
    let mut tree = ui_tree_for(&app).expect("ui tree");
    tree.update([400.0, 200.0], SafeAreaInsets::ZERO);

    let slot = tree.widgets().slot(0).expect("button widget");
    assert_eq!(slot.kind, WidgetKind::Button);
    assert!(slot.image.resolved);
    assert_eq!(slot.button.icon_size, 40.0);

    let rect = tree.rect(1).expect("button rect");
    assert!((rect.width - 240.0).abs() < 0.01);
    assert!((rect.height - 96.0).abs() < 0.01);
    assert_eq!(tree.hit_map().len(), 1);

    let mut batch = QuadBatch::with_capacity(8);
    emit_ui_pass(
        &tree,
        &UiTheme::default(),
        None,
        [400.0, 200.0],
        SafeAreaInsets::ZERO,
        UiPass::Base,
        &mut batch,
    );
    assert_eq!(batch.len(), 2, "button plate + icon sprite quad");
    assert_eq!(batch.instances()[1].mode(), QUAD_MODE_SPRITE);
    assert_eq!(batch.instances()[1].atlas_id(), 1);
}
