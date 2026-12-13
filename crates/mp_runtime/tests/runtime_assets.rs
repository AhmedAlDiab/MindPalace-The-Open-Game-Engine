use mp_platform::AssetSource;
use mp_runtime::{GameApp, particles::EmitterSpec};
use std::{path::Path, sync::Arc};

struct Assets;
impl AssetSource for Assets {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let text = match path.to_string_lossy().replace('\\', "/").as_str() {
            "assets/atlas.json" => r#"{"image":"a.rgba","width":2,"height":2,"frames":{}}"#,
            "assets/font.json" => {
                r#"{"image":"font.rgba","width":2,"height":2,"size":12,"px_range":4,"line_height":14}"#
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
