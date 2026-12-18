use mp_platform::AssetSource;
use mp_runtime::{GameApp, particles::EmitterSpec};
use std::{path::Path, sync::Arc};

struct Assets;
impl AssetSource for Assets {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let text = match path.to_string_lossy().replace('\\', "/").as_str() {
            "assets/atlas.json" | "assets/a.json" | "assets/b.json" | "assets/c.json"
            | "assets/d.json" => {
                r#"{"image":"a.rgba","width":2,"height":2,"frames":{"idle":{"x":0,"y":0,"w":2,"h":2}}}"#
            }
            "assets/font.json" => {
                r#"{"image":"font.rgba","width":2,"height":2,"size":12,"px_range":4,"line_height":14}"#
            }
            "scenes/overlay.json" => {
                r#"{"version":1,"name":"overlay","canvas":{"width":200,"height":400},"root_entities":[{"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"../assets/d.json","frame":"idle"}}}]}"#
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
fn reload_sparse_slots_keep_survivors_and_never_reuse_freed_ids() {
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

    // Adding `d` must allocate monotonic slot 4 — never silently reusing freed slot 2.
    let slot_d = app.load_atlas("../assets/d.json").unwrap();
    assert_eq!(slot_d, 4);

    // Pushing and popping an overlay also advances the same monotonic allocator.
    assert!(app.push_scene("scenes/overlay.json"));
    app.step();
    let overlay_d = atlas_slot(&app, "../assets/d.json").unwrap();
    assert_eq!(overlay_d, 5);
    assert!(app.pop_scene());
    app.step();

    let after_pop = app.load_atlas("../assets/b.json").unwrap();
    assert_eq!(after_pop, 6);
}
