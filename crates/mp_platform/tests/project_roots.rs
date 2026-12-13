use std::path::{Path, PathBuf};

use mp_platform::assets::{find_project_root, project_root};

fn fixture(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mp-project-roots-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn nearest_marker_stops_discovery_but_only_mindpalace_is_an_asset_root() {
    let root = fixture("nested-boundaries");
    let outer = root.join("outer");
    let compiled = outer.join("compiled");
    let scene = compiled.join("scenes/main.scene.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    std::fs::write(outer.join("mindpalace.toml"), "[project]\nname='outer'\n").unwrap();
    std::fs::write(compiled.join("Cargo.toml"), "[workspace]\n").unwrap();

    assert_eq!(find_project_root(&scene), Some(compiled.clone()));
    assert_eq!(project_root(&scene), scene.parent().unwrap());

    std::fs::write(
        compiled.join("mindpalace.toml"),
        "[project]\nname='inner'\n",
    )
    .unwrap();
    assert_eq!(find_project_root(&scene), Some(compiled.clone()));
    assert_eq!(project_root(&scene), compiled);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn markerless_scene_uses_its_absolute_directory() {
    let root = fixture("markerless");
    let scene = root.join("main.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert_eq!(project_root(&scene), root);
    assert!(project_root(Path::new("relative.scene.json")).is_absolute());
    let _ = std::fs::remove_dir_all(root);
}
