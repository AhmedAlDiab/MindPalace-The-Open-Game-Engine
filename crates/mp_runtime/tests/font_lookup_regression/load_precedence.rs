//! Cold font loading honors scene-local metadata before cached root aliases.

use std::path::Path;
use std::sync::Arc;

use mp_platform::AssetSource;
use mp_runtime::{BuildError, GameApp};

use super::{scene, source};

fn app_with_local_alpha(valid: bool) -> GameApp {
    let scene = scene();
    let mut source = source(&scene);
    let bytes = if valid {
        source
            .read_bytes(Path::new("assets/fonts/second.msdf.json"))
            .unwrap()
    } else {
        b"{".to_vec()
    };
    Arc::get_mut(&mut source)
        .unwrap()
        .insert("scenes/assets/fonts/alpha.msdf.json", bytes)
        .unwrap();
    GameApp::from_scene_with_source(scene, 7, source, "scenes/level.scene.json").unwrap()
}

#[test]
fn load_font_prefers_scene_metadata_over_cached_root_alias() {
    let mut app = app_with_local_alpha(true);
    let root = app.font_asset("assets/fonts/alpha.msdf.json").unwrap();
    let root_slot = root.texture_slot_id;
    assert_eq!(root.meta.line_height, 36.0);
    assert_eq!(root.meta_path, Path::new("assets/fonts/alpha.msdf.json"));
    assert_eq!(app.font_assets().count(), 2);
    let revision = app.asset_revision();

    let local_slot = app.load_font("assets/fonts/alpha.msdf.json").unwrap();
    assert_ne!(local_slot, root_slot);
    let local = app.font_asset("assets/fonts/alpha.msdf.json").unwrap();
    assert_eq!(local.texture_slot_id, local_slot);
    assert_eq!(local.meta.line_height, 40.0);
    assert_eq!(
        local.meta_path,
        Path::new("scenes/assets/fonts/alpha.msdf.json")
    );
    assert_eq!(local.image_path, Path::new("scenes/assets/fonts/font.rgba"));
    assert_eq!(app.font_assets().count(), 3);
    assert_eq!(app.asset_revision(), revision + 1);
    let root = app.font_asset("../assets/fonts/alpha.msdf.json").unwrap();
    assert_eq!(root.texture_slot_id, root_slot);
    assert_eq!(root.meta.line_height, 36.0);

    for reference in [
        "assets/fonts/alpha.msdf.json",
        "assets/./fonts/alpha.msdf.json",
    ] {
        assert_eq!(app.load_font(reference).unwrap(), local_slot);
        assert_eq!(app.font_assets().count(), 3);
        assert_eq!(app.asset_revision(), revision + 1);
    }
}

#[test]
fn load_font_rejects_malformed_scene_metadata_despite_cached_root() {
    let mut app = app_with_local_alpha(false);
    let root = app.font_asset("assets/fonts/alpha.msdf.json").unwrap();
    let root_slot = root.texture_slot_id;
    assert_eq!(root.meta.line_height, 36.0);
    assert_eq!(app.font_assets().count(), 2);
    let revision = app.asset_revision();

    assert!(matches!(
        app.load_font("assets/fonts/alpha.msdf.json"),
        Err(BuildError::Asset(_))
    ));
    assert_eq!(app.asset_revision(), revision);
    assert_eq!(app.font_assets().count(), 2);
    for reference in [
        "assets/fonts/alpha.msdf.json",
        "../assets/fonts/alpha.msdf.json",
    ] {
        let root = app.font_asset(reference).unwrap();
        assert_eq!(root.texture_slot_id, root_slot);
        assert_eq!(root.meta.line_height, 36.0);
    }
}
