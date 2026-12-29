//! A scene is data: its asset references may not leave the project root.
//!
//! These exercise the full path the runtime takes (`GameApp::from_scene_with_source`
//! → `resolve_within` → `AssetSource::read_bytes`) on a real temp project, so a
//! regression in either half is caught here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mp_platform::{AssetSource, FsAssetSource};
use mp_runtime::GameApp;

fn project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("mp-containment-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("scenes")).expect("scenes");
    std::fs::create_dir_all(root.join("assets").join("tex")).expect("assets");
    std::fs::write(root.join("mindpalace.toml"), "[project]\nname = \"t\"\n").expect("toml");
    root
}

fn scene_json(atlas: &str) -> String {
    format!(
        r#"{{
  "version": 1,
  "name": "containment",
  "canvas": {{ "width": 100, "height": 100 }},
  "root_entities": [{{
    "id": 1,
    "components": {{
      "Transform": {{ "x": 10.0, "y": 10.0 }},
      "SpriteRenderer": {{ "atlas": "{atlas}", "frame": "a" }}
    }}
  }}]
}}"#
    )
}

fn load(root: &Path, atlas: &str) -> Result<GameApp, mp_runtime::BuildError> {
    let scene_path = root.join("scenes").join("main.scene.json");
    let text = scene_json(atlas);
    std::fs::write(&scene_path, &text).expect("scene");
    // Deserialize directly so the runtime `resolve_within` containment layer is
    // exercised even when schema validation would reject `UNSAFE_PATH` upfront.
    let scene: mp_schema::Scene = serde_json::from_str(&text).expect("valid scene json");
    let source: Arc<dyn AssetSource> = Arc::new(FsAssetSource::new(root));
    GameApp::from_scene_with_source(scene, 42, source, scene_path)
}

#[test]
fn an_atlas_inside_the_project_loads() {
    let root = project("inside");
    std::fs::write(
        root.join("assets").join("tex").join("a.atlas.json"),
        r#"{"version":1,"image":"a.rgba","width":2,"height":2,
            "frames":{"a":{"x":0,"y":0,"w":2,"h":2}}}"#,
    )
    .expect("atlas meta");
    std::fs::write(
        root.join("assets").join("tex").join("a.rgba"),
        vec![0u8; 2 * 2 * 4],
    )
    .expect("atlas image");

    let app = load(&root, "../assets/tex/a.atlas.json").expect("in-project atlas loads");
    let atlas = app.atlas_assets().next().expect("one atlas");
    // The resolved paths are root-relative, which is what the source reads.
    assert_eq!(atlas.image_path, PathBuf::from("assets/tex/a.rgba"));
    assert!(!atlas.image_path.is_absolute());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_parent_traversal_out_of_the_project_is_refused() {
    let root = project("escape");
    let Err(err) = load(&root, "../../../outside/secret.atlas.json") else {
        panic!("escape must fail");
    };
    let message = err.to_string();
    assert!(
        message.contains("escapes the project root"),
        "error must name the containment failure, got: {message}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_absolute_atlas_reference_is_refused() {
    let root = project("absolute");
    let outside = std::env::temp_dir().join("mp-containment-outside.atlas.json");
    std::fs::write(&outside, "{}").expect("outside file");
    // JSON strings need `/`: a raw Windows path would be an invalid escape.
    let absolute = outside.to_string_lossy().replace('\\', "/");
    let Err(err) = load(&root, &absolute) else {
        panic!("absolute must fail");
    };
    let message = err.to_string();
    assert!(
        message.contains("absolute"),
        "error must name the absolute reference, got: {message}"
    );
    let _ = std::fs::remove_file(&outside);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_virtual_namespace_lets_a_scene_reference_its_own_assets() {
    // The Android asset table has no filesystem root: `scenes/game.scene.json`
    // must resolve `../assets/...` inside the namespace, not against the device
    // working directory (that made the packaged app abort at startup).
    struct VirtualAssets {
        files: BTreeMap<String, Vec<u8>>,
        reads: Mutex<Vec<String>>,
    }

    impl AssetSource for VirtualAssets {
        fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            let key = path.to_string_lossy().replace('\\', "/");
            self.reads.lock().unwrap().push(key.clone());
            self.files.get(&key).cloned().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, format!("missing {key}"))
            })
        }
    }

    let mut files = BTreeMap::new();
    files.insert(
        "assets/tex/a.atlas.json".to_owned(),
        br#"{"version":1,"image":"a.rgba","width":2,"height":2,
             "frames":{"a":{"x":0,"y":0,"w":2,"h":2}}}"#
            .to_vec(),
    );
    files.insert("assets/tex/a.rgba".to_owned(), vec![0u8; 2 * 2 * 4]);
    let source = Arc::new(VirtualAssets {
        files,
        reads: Mutex::new(Vec::new()),
    });

    let text = scene_json("../assets/tex/a.atlas.json");
    let scene = mp_schema::validate_scene("game.scene.json", &text).expect("valid scene");
    let app = GameApp::from_scene_with_source(
        scene,
        42,
        source.clone(),
        Path::new("scenes/game.scene.json"),
    )
    .expect("a virtual namespace resolves its own assets");

    let atlas = app.atlas_assets().next().expect("one atlas");
    assert_eq!(atlas.image_path, PathBuf::from("assets/tex/a.rgba"));
    let reads = source.reads.lock().unwrap().clone();
    assert!(
        reads.iter().any(|path| path == "assets/tex/a.atlas.json"),
        "the namespace-relative path was read: {reads:?}"
    );
    assert!(
        reads.iter().all(|path| !path.starts_with("..")),
        "no read escapes the namespace: {reads:?}"
    );
}

#[test]
fn the_filesystem_source_refuses_to_read_outside_its_root() {
    let root = project("source");
    std::fs::write(root.join("assets").join("ok.rgba"), vec![1u8; 16]).expect("asset");
    let source = FsAssetSource::new(&root);

    assert_eq!(
        source
            .read_bytes(Path::new("assets/ok.rgba"))
            .expect("inside"),
        vec![1u8; 16]
    );
    let parent = source
        .read_bytes(Path::new("../secret.rgba"))
        .expect_err("parent traversal");
    assert_eq!(parent.kind(), std::io::ErrorKind::InvalidInput);
    let absolute = source
        .read_bytes(&root.join("assets").join("ok.rgba"))
        .expect_err("absolute path");
    assert_eq!(absolute.kind(), std::io::ErrorKind::InvalidInput);
    let _ = std::fs::remove_dir_all(&root);
}
