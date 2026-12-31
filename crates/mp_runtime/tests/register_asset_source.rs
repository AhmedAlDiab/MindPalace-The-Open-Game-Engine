//! Regression test confirming `AssetSource` is attached before `GamePlugin::register`.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mp_platform::AssetSource;
use mp_runtime::{GameApp, GamePlugin};
use mp_schema::Scene;

struct MapSource(BTreeMap<String, Vec<u8>>);

impl AssetSource for MapSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let key = path.to_string_lossy().replace('\\', "/");
        self.0
            .get(&key)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, key))
    }
}

struct PreloadAtlasPlugin(Arc<AtomicBool>);

impl GamePlugin for PreloadAtlasPlugin {
    fn register(&self, app: &mut GameApp) {
        let slot = app
            .load_atlas("ui.atlas.json")
            .expect("AssetSource must already be attached during GamePlugin::register");
        assert!(slot > 0);
        self.0.store(true, Ordering::SeqCst);
    }
}

#[test]
fn asset_source_is_attached_before_plugin_register() {
    let atlas_json = r#"{
        "version": 1,
        "image": "ui.rgba",
        "width": 1,
        "height": 1,
        "frames": {
            "px": { "x": 0, "y": 0, "w": 1, "h": 1 }
        }
    }"#;
    let mut files = BTreeMap::new();
    files.insert("ui.atlas.json".to_owned(), atlas_json.as_bytes().to_vec());
    files.insert("ui.rgba".to_owned(), vec![255, 255, 255, 255]);
    let source = Arc::new(MapSource(files));
    let scene: Scene = serde_json::from_str(
        r#"{
            "version": 1,
            "name": "preload_test",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": []
        }"#,
    )
    .unwrap();
    let called = Arc::new(AtomicBool::new(false));
    let plugin = PreloadAtlasPlugin(Arc::clone(&called));
    let mut app =
        GameApp::from_scene_with_source_and_plugin(scene, 1, source, "main.scene.json", &plugin)
            .expect("app builds cleanly");
    assert!(called.load(Ordering::SeqCst));
    assert!(app.load_atlas("ui.atlas.json").is_ok());
}
