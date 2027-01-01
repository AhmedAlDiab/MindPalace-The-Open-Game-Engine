//! Strict virtual font lookup, slot identity, reload, and retained text regressions.

use std::path::Path;
use std::sync::Arc;

use mp_core::StableId;
use mp_platform::assets::MemoryAssetSource;
use mp_runtime::{DeclarativePlugin, GameApp, GamePlugin};
use mp_schema::Scene;
use serde_json::json;

#[path = "font_lookup_regression/load_precedence.rs"]
mod load_precedence;

fn scene() -> Scene {
    serde_json::from_value(json!({
        "version": 1, "name": "fonts", "canvas": {"width": 320, "height": 240},
        "root_entities": [
            {"id": 1, "components": {"Transform": {}, "TextMsdf": {
                "font": "../assets/fonts/alpha.msdf.json", "text": "HELLO", "size": 32}}},
            {"id": 2, "components": {"Transform": {}, "TextMsdf": {
                "font": "../assets/fonts/second.msdf.json", "text": "HELLO", "size": 32}}}
        ],
        "ui": {"theme": {"font": "assets/fonts/second.msdf.json"},
            "root": {"type": "text", "name": "title", "text": "HELLO"}},
        "prefabs": {"label": {"components": {"Transform": {}, "TextMsdf": {
            "font": "assets/fonts/second.msdf.json", "text": "HELLO", "size": 32}}}}
    }))
    .unwrap()
}

fn source(scene: &Scene) -> Arc<MemoryAssetSource> {
    let mut source = MemoryAssetSource::new(64 * 1024, 8);
    for (path, advance, height) in [
        ("assets/fonts/alpha.msdf.json", 10, 36),
        ("assets/fonts/second.msdf.json", 20, 40),
        ("other/second.msdf.json", 30, 44),
    ] {
        let mut glyphs = serde_json::Map::new();
        for ch in ["H", "E", "L", "O"] {
            glyphs.insert(
                ch.into(),
                json!({"x": 0, "y": 0, "w": advance, "h": 20, "advance": advance}),
            );
        }
        let metadata = json!({
            "version": 1, "image": "font.rgba", "width": 64, "height": 64,
            "size": 32, "px_range": 4, "line_height": height, "glyphs": glyphs
        });
        source
            .insert(path, serde_json::to_vec(&metadata).unwrap())
            .unwrap();
    }
    source
        .insert(
            "scenes/level.scene.json",
            serde_json::to_vec(scene).unwrap(),
        )
        .unwrap();
    let overlay = br#"{
        "version":1,"name":"overlay","canvas":{"width":320,"height":240},
        "root_entities":[{"id":9,"components":{"Transform":{},"TextMsdf":{
            "font":"other/second.msdf.json","text":"HELLO","size":32}}}]
    }"#;
    source
        .insert("scenes/overlay.scene.json", overlay.to_vec())
        .unwrap();
    Arc::new(source)
}

fn app() -> GameApp {
    GameApp::from_scene_path_with_plugin(
        "scenes/level.scene.json",
        7,
        source(&scene()),
        &DeclarativePlugin,
    )
    .unwrap()
}

#[test]
fn canonical_named_font_selects_second_metadata_without_alias_slots() {
    let mut app = app();
    let alpha = app.first_font().unwrap();
    let second = app.font_asset("assets/fonts/second.msdf.json").unwrap();
    assert_ne!(alpha.texture_slot_id, second.texture_slot_id);
    assert_eq!(alpha.meta.line_height, 36.0);
    assert_eq!(second.meta.line_height, 40.0);
    assert_eq!(second.reference, "../assets/fonts/second.msdf.json");
    assert_eq!(second.meta_path, Path::new("assets/fonts/second.msdf.json"));
    let slot = second.texture_slot_id;
    assert_eq!(app.ui_font_asset().unwrap().texture_slot_id, slot);
    assert_eq!(app.measure_text("HELLO", 32.0, None), Some([50.0, 36.0]));
    assert_eq!(
        app.measure_text_with_font("assets/fonts/second.msdf.json", "HELLO", 32.0, None),
        Some([100.0, 40.0])
    );
    for alias in [
        "../assets/fonts/second.msdf.json",
        "assets/./fonts/second.msdf.json",
        "assets/fonts/../fonts/second.msdf.json",
        "..\\assets\\fonts/second.msdf.json",
    ] {
        assert_eq!(
            app.font_asset(alias).unwrap().texture_slot_id,
            slot,
            "{alias}"
        );
        let revision = app.asset_revision();
        assert_eq!(app.load_font(alias).unwrap(), slot);
        assert_eq!(app.asset_revision(), revision);
    }
    for invalid in [
        "",
        "second.msdf.json",
        "../../assets/fonts/second.msdf.json",
        "@background/1",
        "./@background/1",
        "/assets/fonts/second.msdf.json",
    ] {
        assert!(app.font_asset(invalid).is_none(), "{invalid}");
    }
    assert_eq!(app.font_assets().count(), 2);
    assert_eq!(app.missing_text_fonts(), 0);
    let quads = app.quads();
    let second_quads: Vec<_> = quads
        .iter()
        .filter(|quad| quad.atlas_id() == slot)
        .collect();
    assert_eq!(second_quads.len(), 5);
    assert!(
        second_quads
            .iter()
            .all(|quad| quad.mode() == mp_render_2d::QUAD_MODE_MSDF)
    );
    assert!(app.try_spawn_prefab("label", 20.0, 20.0).is_some());
}

#[test]
fn canonical_load_keeps_same_basename_directories_distinct_and_rolls_back_failure() {
    let mut app = app();
    let second = app
        .font_asset("assets/fonts/second.msdf.json")
        .unwrap()
        .texture_slot_id;
    app.update_component::<mp_schema::TextMsdf, _>(StableId(2), |text| {
        text.font = "other/second.msdf.json".into();
    })
    .unwrap();
    assert_eq!(app.missing_text_fonts(), 1);
    let other = app.load_font("other/second.msdf.json").unwrap();
    assert_eq!(app.missing_text_fonts(), 0);
    assert_ne!(second, other);
    assert_eq!(app.font_assets().count(), 3);
    let revision = app.asset_revision();
    assert_eq!(app.load_font("../other/second.msdf.json").unwrap(), other);
    assert_eq!(app.asset_revision(), revision);
    let hash = app.snapshot().state_hash;
    let mut missing = scene();
    missing.root_entities[1]
        .components
        .text_msdf
        .as_mut()
        .unwrap()
        .font = "../assets/fonts/absent.msdf.json".into();
    assert!(app.reload_scene(missing.clone()).is_err());
    assert_eq!(app.asset_revision(), revision);
    assert_eq!(app.snapshot().state_hash, hash);
    assert_eq!(app.font_assets().count(), 3);
    assert_eq!(app.ui_font_asset().unwrap().texture_slot_id, second);
    assert!(
        GameApp::from_scene_with_source(missing, 7, source(&scene()), "scenes/level.scene.json")
            .is_err()
    );
    assert!(
        app.load_font("../../assets/fonts/second.msdf.json")
            .is_err()
    );
}

struct Preload;

impl GamePlugin for Preload {
    fn register(&self, app: &mut GameApp) {
        app.load_font("assets/fonts/second.msdf.json").unwrap();
    }
}

#[test]
fn plugin_preload_reuses_canonical_slot_and_asset_reload_preserves_drop_counter() {
    let mut app = GameApp::from_scene_with_source_and_plugin(
        scene(),
        7,
        source(&scene()),
        "scenes/level.scene.json",
        &Preload,
    )
    .unwrap();
    assert_eq!(app.font_assets().count(), 2);
    let slot = app.ui_font_asset().unwrap().texture_slot_id;
    assert!(!app.ui_set_label("title", &"x".repeat(97)));
    app.reload_assets().unwrap();
    assert_eq!(app.font_assets().count(), 2);
    assert_eq!(app.ui_font_asset().unwrap().texture_slot_id, slot);
    assert_eq!(app.dropped_labels(), 1);
}

#[test]
fn scene_stack_does_not_expose_frozen_fonts_as_active_aliases() {
    let mut app = app();
    let original = app.ui_font_asset().unwrap().texture_slot_id;
    assert!(!app.ui_set_label("title", &"x".repeat(97)));
    assert!(app.push_scene("scenes/overlay.scene.json"));
    app.step();
    assert_eq!(app.take_scene_error(), None);
    assert_eq!(app.scene_depth(), 2);
    assert_eq!(app.dropped_labels(), 0);
    assert_eq!(app.first_font().unwrap().meta.line_height, 44.0);
    assert!(app.font_asset("assets/fonts/second.msdf.json").is_none());
    let key = format!("@background/{original}");
    let frozen = app.font_asset(&key).unwrap();
    assert_eq!(frozen.texture_slot_id, original);
    assert_eq!(frozen.meta.line_height, 40.0);
    assert!(app.font_asset(&format!("./{key}")).is_none());
    assert!(
        app.font_asset(&format!("@background\\{original}"))
            .is_none()
    );
    assert!(!app.ui_set_label("missing", &"x".repeat(97)));
    assert!(app.pop_scene());
    app.step();
    assert_eq!(app.scene_depth(), 1);
    assert_eq!(app.dropped_labels(), 0);
    assert_eq!(app.ui_font_asset().unwrap().texture_slot_id, original);
}

#[test]
fn retained_entity_and_hud_buffers_clear_hello_without_ghosts() {
    let mut app = app();
    assert!(app.set_text(StableId(1), ""));
    let mut quads = Vec::with_capacity(32);
    app.quads_into(&mut quads);
    assert_eq!(quads.len(), 5, "HELLO must have five real glyphs");
    let capacity = quads.capacity();
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let mut batch = mp_render_2d::QuadBatch::with_capacity(32);
    for text in ["", "HELLO", "", "HELLO", ""] {
        assert!(app.set_text(StableId(2), text));
        app.quads_into(&mut quads);
        assert_eq!(quads.len(), text.len());
        assert_eq!(quads.capacity(), capacity);
        assert!(app.ui_set_label("title", text));
        app.present_headless_ui(&mut ui);
        batch.clear();
        let (theme, font) = mp_runtime::ui::ui_style_for(&app);
        mp_runtime::ui::emit_ui_pass(
            ui.as_ref().unwrap(),
            &theme,
            font,
            [320.0, 240.0],
            mp_platform::SafeAreaInsets::ZERO,
            mp_runtime::ui::UiPass::Base,
            &mut batch,
        );
        assert_eq!(batch.len(), text.len());
    }
    // Entity clearing must not discard a different drawable's geometry.
    assert!(app.set_component(StableId(1), mp_schema::ShapeSdf::default()));
    app.quads_into(&mut quads);
    assert_eq!(quads.len(), 1);
    assert!(app.set_text(StableId(2), "HELLO"));
    app.quads_into(&mut quads);
    assert_eq!(quads.len(), 6);
}
