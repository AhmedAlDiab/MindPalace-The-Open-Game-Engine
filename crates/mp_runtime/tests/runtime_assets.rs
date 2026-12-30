use mp_platform::AssetSource;
use mp_runtime::{GameApp, particles::EmitterSpec};
use std::{path::Path, sync::Arc};

struct Assets;
impl AssetSource for Assets {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let text = match path.to_string_lossy().replace('\\', "/").as_str() {
            "assets/atlas.json" | "assets/a.json" | "assets/b.json" | "assets/c.json"
            | "assets/d.json" | "scenes/d.json" => {
                r#"{"image":"a.rgba","width":2,"height":2,"frames":{"idle":{"x":0,"y":0,"w":2,"h":2}}}"#
            }
            "assets/font.json" => {
                r#"{"image":"font.rgba","width":2,"height":2,"size":12,"px_range":4,"line_height":14}"#
            }
            "scenes/overlay.json" => {
                r#"{"version":1,"name":"overlay","canvas":{"width":200,"height":400},"root_entities":[{"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/d.json","frame":"idle"}}}]}"#
            }
            "scenes/broken.json" => {
                r#"{"version":1,"name":"broken","canvas":{"width":200,"height":400},"root_entities":[
                    {"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/a.json","frame":"idle"}}},
                    {"id":2,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/missing.json","frame":"idle"}}}
                ]}"#
            }
            _ => return Err(std::io::ErrorKind::NotFound.into()),
        };
        Ok(text.as_bytes().to_vec())
    }
}

fn app() -> GameApp {
    let scene = serde_json::from_str(r#"{"version":1,"name":"assets","canvas":{"width":200,"height":400},"root_entities":[{"id":1,"components":{"Transform":{},"ShapeSdf":{"shape":"circle","size":[10,10],"z_layer":5}}}]}"#).unwrap();
    GameApp::from_scene_with_source(scene, 42, Arc::new(Assets), "scenes/main.json").unwrap()
}

#[test]
fn initial_metadata_releases_plugin_only_slots_and_keeps_survivors() {
    struct Preload;
    impl mp_runtime::GamePlugin for Preload {
        fn register(&self, app: &mut GameApp) {
            assert_eq!(app.load_font("../assets/font.json").unwrap(), 1);
            assert_eq!(app.load_atlas("../assets/d.json").unwrap(), 2);
        }
    }
    let bytes = Assets.read_bytes(Path::new("scenes/overlay.json")).unwrap();
    let mut app = GameApp::from_scene_with_source_and_plugin(
        serde_json::from_slice(&bytes).unwrap(),
        42,
        Arc::new(Assets),
        "scenes/overlay.json",
        &Preload,
    )
    .unwrap();
    assert_eq!(live_slots(&app), [1, 2]);
    assert!(app.first_font().is_some());
    assert_eq!(app.load_atlas("../assets/a.json").unwrap(), 3);
    assert_eq!(app.load_atlas("../assets/d.json").unwrap(), 2);
}

#[test]
fn upload_generation_changes_only_after_committed_active_reload() {
    let mut app = app();
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    let generation = app.texture_uploads().next().unwrap().generation;
    let broken = Assets.read_bytes(Path::new("scenes/broken.json")).unwrap();
    assert!(
        app.reload_scene(serde_json::from_slice(&broken).unwrap())
            .is_err()
    );
    assert_eq!(app.texture_uploads().next().unwrap().generation, generation);
    app.reload_assets().unwrap();
    let upload = app.texture_uploads().next().unwrap();
    assert_eq!(upload.slot, 1);
    assert_ne!(upload.generation, generation);
    assert!(!upload.frozen);
}

#[test]
fn loading_metadata_preserves_slots_and_notifies_hosts_once() {
    let mut app = app();
    let atlas = app.load_atlas("../assets/atlas.json").unwrap();
    let font = app.load_font("../assets/font.json").unwrap();
    assert_ne!(atlas, font);
    assert_eq!(atlas, 1);
    assert_eq!(app.scene_revision(), 0);
    assert_eq!(app.asset_revision(), 2);
    assert_eq!(app.load_atlas("../assets/atlas.json").unwrap(), atlas);
    assert_eq!(app.load_font("../assets/font.json").unwrap(), font);
    assert_eq!(app.scene_revision(), 0);
    assert_eq!(app.asset_revision(), 2);
    assert_eq!(
        app.first_font().unwrap().image_path,
        Path::new("assets/font.rgba")
    );
    assert!(app.load_atlas("../../escape.json").is_err());
    assert!(app.load_font("../assets/missing.json").is_err());
    assert_eq!(app.scene_revision(), 0);
    assert_eq!(app.asset_revision(), 2);
}

#[test]
fn app_particles_render_and_expire_and_shape_layer_reaches_quad() {
    let mut app = app();
    assert_eq!(app.quads()[0].params[2], 5.0);
    let spec = EmitterSpec {
        lifetime: 0.01,
        ..Default::default()
    };
    assert_eq!(app.particles_mut().emit(&spec, [10.0, 20.0], 3), 3);
    assert_eq!(app.quads().len(), 4);
    app.step();
    assert_eq!(app.particles().alive(), 0);
    assert_eq!(app.quads().len(), 1);
    let shape: mp_schema::ShapeSdf =
        serde_json::from_str(r#"{"shape":"circle","size":[10,10]}"#).unwrap();
    assert_eq!(shape.z_layer, 0.0);
    assert!(
        serde_json::to_value(shape)
            .unwrap()
            .get("z_layer")
            .is_none()
    );
}

fn atlas_slot(app: &GameApp, reference: &str) -> Option<u32> {
    app.atlas_assets()
        .find(|asset| asset.reference == reference)
        .map(|asset| asset.texture_slot_id)
}

#[test]
fn reload_sparse_slots_keep_survivors_and_reuse_lowest_free_id() {
    let initial = serde_json::from_str(
        r#"{"version":1,"name":"slots","canvas":{"width":200,"height":400},"root_entities":[
            {"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/a.json","frame":"idle"}}},
            {"id":2,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/b.json","frame":"idle"}}},
            {"id":3,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/c.json","frame":"idle"}}}
        ]}"#,
    )
    .unwrap();
    let mut app =
        GameApp::from_scene_with_source(initial, 42, Arc::new(Assets), "scenes/main.json").unwrap();
    let slot_a = atlas_slot(&app, "../assets/a.json").unwrap();
    let slot_b = atlas_slot(&app, "../assets/b.json").unwrap();
    let slot_c = atlas_slot(&app, "../assets/c.json").unwrap();
    assert_eq!((slot_a, slot_b, slot_c), (1, 2, 3));

    // Drop middle asset `b`, keep `a` and `c`.
    let dropped = serde_json::from_str(
        r#"{"version":1,"name":"slots","canvas":{"width":200,"height":400},"root_entities":[
            {"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/a.json","frame":"idle"}}},
            {"id":3,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/c.json","frame":"idle"}}}
        ]}"#,
    )
    .unwrap();
    app.reload_scene(dropped).unwrap();
    assert_eq!(atlas_slot(&app, "../assets/a.json"), Some(1));
    assert_eq!(atlas_slot(&app, "../assets/b.json"), None);
    assert_eq!(atlas_slot(&app, "../assets/c.json"), Some(3));

    // The middle hole is available; neither surviving atlas moves.
    let slot_d = app.load_atlas("../assets/d.json").unwrap();
    assert_eq!(slot_d, 2);

    // Even a matching reference in a paused scene keeps its own slot.
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    let overlay_d = atlas_slot(&app, "../assets/d.json").unwrap();
    assert_eq!(overlay_d, 4);
    assert!(app.pop_scene());
    app.step();

    let after_pop = app.load_atlas("../assets/b.json").unwrap();
    assert_eq!(after_pop, 4);
    assert_eq!(atlas_slot(&app, "../assets/d.json"), Some(2));
}

fn live_slots(app: &GameApp) -> Vec<u32> {
    let mut slots: Vec<_> = app
        .atlas_assets()
        .map(|asset| asset.texture_slot_id)
        .chain(app.font_assets().map(|asset| asset.texture_slot_id))
        .collect();
    slots.sort_unstable();
    slots
}

#[test]
fn nested_backgrounds_survive_scene_and_asset_reload_then_pop() {
    let mut app = app();
    assert_eq!(app.load_atlas("d.json").unwrap(), 1);
    assert_eq!(app.load_font("../assets/font.json").unwrap(), 2);
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    assert_eq!(app.load_atlas("d.json").unwrap(), 4);
    assert_eq!(atlas_slot(&app, "d.json"), Some(4));
    assert_eq!(app.load_font("../assets/font.json").unwrap(), 5);
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    assert_eq!(live_slots(&app), [1, 2, 3, 4, 5, 6]);
    app.reload_scene(app.scene().clone()).unwrap();
    assert_eq!(live_slots(&app), [1, 2, 3, 4, 5, 6]);
    assert_eq!(atlas_slot(&app, "../assets/d.json"), Some(6));
    assert!(app.first_font().is_none());
    assert!(app.load_atlas("@background/1").is_err());
    assert!(app.load_font("@background/2").is_err());
    assert_eq!(app.load_font("../assets/font.json").unwrap(), 7);
    app.reload_assets().unwrap();
    assert_eq!(live_slots(&app), [1, 2, 3, 4, 5, 6]);
    assert_eq!(app.load_atlas("../assets/a.json").unwrap(), 7);
    assert!(app.pop_scene());
    app.step();
    assert_eq!(live_slots(&app), [1, 2, 3, 4, 5]);
    assert_eq!(app.first_font().unwrap().texture_slot_id, 5);
    assert_eq!(app.load_atlas("../assets/b.json").unwrap(), 6);
    assert!(app.pop_scene());
    app.step();
    assert_eq!(live_slots(&app), [1, 2]);
    assert_eq!(app.first_font().unwrap().texture_slot_id, 2);
    assert_eq!(app.load_atlas("../assets/c.json").unwrap(), 3);
}

#[test]
fn failed_metadata_preparation_rolls_back_slots_and_revisions() {
    let mut app = app();
    assert_eq!(app.load_font("../assets/font.json").unwrap(), 1);
    let broken = Assets.read_bytes(Path::new("scenes/broken.json")).unwrap();
    assert!(
        app.reload_scene(serde_json::from_slice(&broken).unwrap())
            .is_err()
    );
    assert!(app.push_scene("scenes/broken.json"));
    app.step();
    assert!(app.take_scene_error().is_some());
    assert_eq!(app.scene_depth(), 1);
    assert_eq!(live_slots(&app), [1]);
    assert_eq!((app.scene_revision(), app.asset_revision()), (0, 1));
    assert_eq!(app.load_atlas("../assets/b.json").unwrap(), 2);
}

#[test]
fn replacement_retires_the_whole_stack_only_after_success() {
    let mut app = app();
    app.load_font("../assets/font.json").unwrap();
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    app.request_scene_swap("scenes/broken.json");
    app.run_ticks(60);
    assert!(app.take_scene_error().is_some());
    assert_eq!(app.scene_depth(), 2);
    assert_eq!(live_slots(&app), [1, 2]);
    app.request_scene_swap("scenes/overlay.json");
    app.step();
    assert_eq!(app.load_atlas("../assets/a.json").unwrap(), 3);
    app.run_ticks(60);
    assert_eq!(app.scene_depth(), 1);
    assert_eq!(live_slots(&app), [4]);
    assert_eq!(app.load_atlas("../assets/b.json").unwrap(), 1);
    assert_eq!(app.load_font("../assets/font.json").unwrap(), 2);
    assert_eq!(app.load_atlas("../assets/c.json").unwrap(), 3);
}

#[test]
fn repeated_overlay_and_reload_cycles_keep_slot_ids_bounded() {
    let mut app = app();
    for _ in 0..32 {
        assert_eq!(app.load_font("../assets/font.json").unwrap(), 1);
        assert!(app.push_scene("scenes/overlay.json"));
        app.step();
        assert_eq!(live_slots(&app), [1, 2]);
        assert!(app.pop_scene());
        app.step();
        assert_eq!(app.load_atlas("../assets/a.json").unwrap(), 2);
        app.reload_assets().unwrap();
        assert!(live_slots(&app).is_empty());
    }
}
