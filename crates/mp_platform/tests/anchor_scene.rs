//! How a scene's containment boundary is chosen (the Android startup fix).
//!
//! The runtime must anchor asset references on the source's namespace, not on
//! the host working directory: the APK asset table is virtual, so
//! `scenes/x.json` has to keep resolving `../assets/y` inside it. A filesystem
//! source keeps absolute paths so its root cannot move with the caller's
//! spelling.

use std::path::{Path, PathBuf};

use mp_platform::assets::anchor_scene;
use mp_platform::{AssetSource, FsAssetSource};

/// A source with no filesystem root: the APK asset table, an in-memory set.
struct VirtualSource;

impl AssetSource for VirtualSource {
    fn read_bytes(&self, _path: &Path) -> std::io::Result<Vec<u8>> {
        Ok(Vec::new())
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-anchor-scene-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn a_virtual_source_keeps_the_scene_path_namespace_relative() {
    // Android reads `scenes/game.scene.json` out of the APK and must let the
    // scene use `../assets/...`; the namespace root is the asset table itself.
    let virtual_source = VirtualSource;
    let (scene, root) = anchor_scene(Some(&virtual_source), Path::new("scenes/game.scene.json"));
    assert_eq!(scene, PathBuf::from("scenes/game.scene.json"));
    assert!(root.as_os_str().is_empty(), "virtual root is empty");
    assert_eq!(
        mp_platform::assets::resolve_within(&root, scene.parent().unwrap(), "../assets/a.rgba")
            .unwrap(),
        PathBuf::from("assets/a.rgba")
    );

    // No source at all takes the same path.
    assert_eq!(
        anchor_scene(None, Path::new("scenes/game.scene.json")),
        (PathBuf::from("scenes/game.scene.json"), PathBuf::new())
    );
}

#[test]
fn a_filesystem_source_anchors_both_paths_absolutely() {
    let dir = temp_dir("fs");
    let root = dir.join("game");
    std::fs::create_dir_all(root.join("scenes")).expect("scenes dir");
    std::fs::write(root.join("mindpalace.toml"), "[project]\nname = \"g\"\n").expect("toml");
    let source = FsAssetSource::new(&root);

    // A scene path written relative to the source root is joined to it, which is
    // what `mp_player --path` passes.
    let (scene, anchored) = anchor_scene(Some(&source), Path::new("scenes/game.scene.json"));
    assert!(scene.is_absolute(), "filesystem scene path is absolute");
    assert!(anchored.is_absolute(), "filesystem root is absolute");
    assert!(scene.starts_with(&anchored), "scene stays inside the root");
    assert_eq!(scene, anchored.join("scenes").join("game.scene.json"));

    // A scene path already spelled from the working directory is kept.
    let from_cwd = root.join("scenes").join("game.scene.json");
    assert_eq!(anchor_scene(Some(&source), &from_cwd).0, from_cwd);

    let _ = std::fs::remove_dir_all(&dir);
}
