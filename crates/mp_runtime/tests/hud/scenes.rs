use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mp_platform::AssetSource;
use mp_runtime::replay::run_replay_with_ui;
use mp_runtime::ui::{WidgetEvent, styled_ui_for};
use mp_runtime::{FixedStage, GameApp};

use super::slot;

const SCREEN: &str = r#"{"version":1,"name":"same","canvas":{"width":200,"height":400},
    "ui":{"root":{"type":"toggle","name":"sound","label":"Sound","width":200,"height":60}}}"#;
const EMPTY: &str = r#"{"version":1,"name":"empty","canvas":{"width":200,"height":400}}"#;

struct Scenes;

impl AssetSource for Scenes {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let source = if path.ends_with("empty.json") {
            EMPTY
        } else if path.ends_with("icons.json") {
            r#"{"image":"icons.rgba","width":8,"height":8,
                "frames":{"star":{"x":0,"y":0,"w":4,"h":4}}}"#
        } else {
            SCREEN
        };
        Ok(source.as_bytes().to_vec())
    }
}

fn app() -> GameApp {
    let scene = serde_json::from_str(SCREEN).unwrap();
    GameApp::from_scene_with_source(scene, 7, Arc::new(Scenes), "main.json").unwrap()
}

#[test]
fn image_tint_reaches_the_resolved_sprite_quad() {
    use mp_render_2d::{QUAD_MODE_SPRITE, QuadBatch};
    use mp_runtime::ui::{UiPass, UiTheme, emit_ui_pass};

    let mut app = app();
    let mut scene = app.scene().clone();
    scene.ui = Some(
        serde_json::from_str(
            r#"{"root":{"type":"image","name":"star","atlas":"icons.json","sprite":"star"}}"#,
        )
        .unwrap(),
    );
    app.reload_scene(scene).unwrap();
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let initial = slot(ui.as_ref().unwrap(), "star").image;
    assert!(initial.resolved);
    let red = [1., 0., 0., 1.];
    assert!(app.ui_set_color("star", red));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_ref().unwrap();
    let mut batch = QuadBatch::with_capacity(1);
    emit_ui_pass(
        tree,
        &UiTheme::DARK,
        None,
        [200., 400.],
        app.safe_area(),
        UiPass::Base,
        &mut batch,
    );
    assert_eq!(batch.len(), 1);
    let quad = &batch.instances()[0];
    assert_eq!(quad.mode(), QUAD_MODE_SPRITE);
    assert_eq!(quad.atlas_id(), initial.slot);
    assert_eq!(quad.color_rgba, red);
}

#[derive(Default)]
struct ReloadableAtlas(AtomicBool);

impl AssetSource for ReloadableAtlas {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        assert!(path.ends_with("icons.json"));
        let source = if self.0.load(Ordering::Relaxed) {
            r#"{"image":"icons.rgba","width":16,"height":16,
                "frames":{"star":{"x":4,"y":8,"w":8,"h":6}}}"#
        } else {
            r#"{"image":"icons.rgba","width":16,"height":16,
                "frames":{"star":{"x":0,"y":0,"w":4,"h":4},
                          "old":{"x":4,"y":0,"w":4,"h":4}}}"#
        };
        Ok(source.as_bytes().to_vec())
    }
}

#[test]
fn asset_reload_rebinds_images_without_resetting_live_hud_state() {
    use super::{TouchPhase, touch};

    let scene = serde_json::from_str(
        r#"{"name":"reload","canvas":{"width":200,"height":400},
            "ui":{"root":{"type":"stack","width":200,"height":400,"children":[
                {"type":"button","name":"play","label":"Play","height":50},
                {"type":"toggle","name":"sound","label":"Sound"},
                {"type":"image","name":"icon","atlas":"icons.json","sprite":"star"},
                {"type":"image","name":"fixed","atlas":"icons.json","sprite":"star",
                 "width":4,"tint":[0,1,0,1]},
                {"type":"image","name":"gone","atlas":"icons.json","sprite":"old"}
            ]}}}"#,
    )
    .unwrap();
    let assets = Arc::new(ReloadableAtlas::default());
    let mut app = GameApp::from_scene_with_source(scene, 7, assets.clone(), "main.json").unwrap();
    let handle = app.ui_create_badge("tag", "initial").unwrap();
    let tint = [1., 0., 0., 0.5];
    assert!(app.ui_set_color("icon", tint));
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    let icon = slot(tree, "icon");
    assert_eq!(icon.image.uv, [0., 0., 0.25, 0.25]);
    let rect = tree.rect(usize::from(icon.node)).unwrap();
    assert_eq!([rect.width, rect.height], [4., 4.]);
    assert!(slot(tree, "gone").image.resolved);
    assert!(tree.set_toggle("sound", true));
    assert!(tree.set_label("tag", "live"));
    assert!(tree.apply_touch(touch(TouchPhase::Down), app.ui_events_mut()));

    assets.0.store(true, Ordering::Relaxed);
    app.reload_assets().unwrap();
    assert!(app.sync_ui(&mut ui));
    assert!(!app.sync_ui(&mut ui));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    let icon = slot(tree, "icon");
    assert_eq!(icon.image.uv, [0.25, 0.5, 0.75, 0.875]);
    assert_eq!(
        icon.image.slot,
        app.atlas_assets().next().unwrap().texture_slot_id
    );
    assert_eq!(icon.image.size, [8., 6.]);
    assert_eq!(icon.image.tint, tint);
    let rect = tree.rect(usize::from(icon.node)).unwrap();
    assert_eq!([rect.width, rect.height], [8., 6.]);
    let fixed = slot(tree, "fixed");
    assert_eq!(fixed.image.tint, [0., 1., 0., 1.]);
    let rect = tree.rect(usize::from(fixed.node)).unwrap();
    assert_eq!([rect.width, rect.height], [4., 6.]);
    let gone = slot(tree, "gone").image;
    assert!(!gone.resolved);
    assert_eq!(gone.slot, 0);
    assert_eq!(gone.uv, [0.; 4]);
    assert!(slot(tree, "sound").toggle.on);
    assert_eq!(slot(tree, "tag").label.as_str(), "live");
    assert!(tree.apply_touch(touch(TouchPhase::Up), app.ui_events_mut()));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    assert!(app.ui_remove(handle));
}

#[test]
fn push_pop_isolates_handles_and_restores_presented_badges() {
    let mut app = app();
    let base = app.ui_create_badge("points", "0").unwrap();
    assert!(app.ui_set_label("points", "12"));
    assert!(app.ui_set_visible("points", false));
    assert!(app.ui_set_toggle("sound", true));
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    assert!(app.ui_set_label("sound", "must not leak"));
    assert!(app.push_scene("same.json"));
    app.step();
    assert_eq!(app.scene_depth(), 2);
    assert!(!app.ui_remove(base));
    let overlay = app.ui_create_badge("points", "overlay").unwrap();
    assert_ne!(overlay, base);
    app.present_headless_ui(&mut ui);
    let tree = ui.as_ref().unwrap();
    assert!(!slot(tree, "sound").toggle.on);
    assert_eq!(slot(tree, "sound").label.as_str(), "Sound");
    assert_eq!(slot(tree, "points").label.as_str(), "overlay");
    assert!(!tree.node_hidden(slot(tree, "points").node));
    assert!(app.ui_set_label("points", "discard"));
    assert!(app.pop_scene());
    app.step();
    assert!(!app.ui_remove(overlay));
    assert_eq!(app.present_ui(&mut ui), 0);
    let tree = ui.as_ref().unwrap();
    assert_eq!(slot(tree, "points").label.as_str(), "12");
    assert!(tree.node_hidden(slot(tree, "points").node));
    assert!(app.ui_remove(base));
    let replacement = app.ui_create_badge("points", "13").unwrap();
    assert_ne!(overlay, replacement);
    assert!(!app.ui_remove(overlay));
}

#[test]
fn identical_reload_and_swap_retire_old_handles_even_without_a_document() {
    let mut app = app();
    let old = app.ui_create_badge("points", "1").unwrap();
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    app.reload_scene(app.scene().clone()).unwrap();
    assert!(app.sync_ui(&mut ui));
    assert!(ui.as_ref().unwrap().node_by_name("points").is_none());
    let current = app.ui_create_badge("points", "2").unwrap();
    assert!(!app.ui_remove(old));
    assert!(app.ui_set_toggle("sound", true));
    app.present_headless_ui(&mut ui);
    app.request_scene_swap("same.json");
    app.run_ticks(60);
    assert!(app.sync_ui(&mut ui));
    assert!(!slot(ui.as_ref().unwrap(), "sound").toggle.on);
    assert!(!app.ui_remove(current));
    app.request_scene_swap("empty.json");
    app.run_ticks(60);
    assert_eq!(app.scene().name, "empty");
    assert!(app.ui_set_visible("points", false));
    assert_eq!(app.present_ui(&mut ui), 0);
    assert!(ui.is_none() && app.ui_mutations().is_empty());
    let handle = app.ui_create_badge("points", "3").unwrap();
    assert!(!app.ui_remove(current));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_ref().unwrap();
    assert!(tree.hit_map().is_empty());
    assert!(!tree.node_hidden(slot(tree, "points").node));
    assert!(styled_ui_for(&app).is_some());
    assert!(app.ui_remove(handle));
    app.present_headless_ui(&mut ui);
    assert!(ui.is_none() && styled_ui_for(&app).is_none());
}

#[test]
fn replay_routes_through_decorations_and_keeps_the_last_live_presentation() {
    let mut app = app();
    app.add_fixed_system(FixedStage::Update, |app| match app.tick() {
        1 => {
            assert!(app.ui_set_toggle("sound", true));
            app.ui_create_badge("over", "first").unwrap();
        }
        2 => {
            assert!(app.ui_mutations().is_empty());
            assert_eq!(
                app.ui_events(),
                &[WidgetEvent::ToggleChanged {
                    widget: 0,
                    on: false
                }]
            );
            assert!(app.touch_events().is_empty());
            assert!(app.ui_set_label("sound", "off"));
        }
        3 => assert!(app.ui_set_label("over", "last")),
        _ => unreachable!(),
    });
    let input = serde_json::from_str(
        r#"{"events":[{"tick":2,"phase":"down","x":100,"y":12},
                       {"tick":2,"phase":"up","x":100,"y":12}]}"#,
    )
    .unwrap();
    let tree = run_replay_with_ui(&mut app, Some(input), 3).unwrap();
    assert!(app.ui_mutations().is_empty());
    assert!(!slot(&tree, "sound").toggle.on);
    assert_eq!(slot(&tree, "sound").label.as_str(), "off");
    assert_eq!(slot(&tree, "over").label.as_str(), "last");
}
