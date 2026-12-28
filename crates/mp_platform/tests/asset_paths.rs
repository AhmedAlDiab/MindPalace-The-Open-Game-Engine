//! Containment contract for scene asset references (SEC-01).
//!
//! A scene is data, so a reference must not be able to read a file outside the
//! project: no absolute paths, no `..` above the root, and no symlink inside the
//! root that points out of it. Legitimate scene-relative references must keep
//! resolving to the same path the runtime reads.

use std::path::{Path, PathBuf};

use mp_platform::assets::{AssetPathError, find_project_root, resolve_within};

#[test]
fn normalize_collapses_dot_and_parent_segments() {
    use mp_platform::assets::normalize_asset_path;
    assert_eq!(
        normalize_asset_path(Path::new("assets/scenes"), "../textures/./a.rgba"),
        PathBuf::from("assets/textures/a.rgba")
    );
    assert_eq!(
        normalize_asset_path(Path::new("textures"), "..\\fonts\\..\\textures\\b.rgba"),
        PathBuf::from("textures/b.rgba")
    );
    // A leading parent that escapes the root is clamped, never emitted.
    assert_eq!(
        normalize_asset_path(Path::new("scenes"), "../../escape.rgba"),
        PathBuf::from("escape.rgba")
    );
}

#[test]
fn backslash_parent_traversal_clamps_like_a_slash() {
    use mp_platform::assets::normalize_asset_path;
    // Authored on Windows, loaded on any host: never emit a `..` segment.
    assert_eq!(
        normalize_asset_path(Path::new("textures"), "..\\..\\escape.rgba"),
        PathBuf::from("escape.rgba")
    );
    let normalized = normalize_asset_path(Path::new("scenes"), "..\\..\\..\\etc\\passwd.rgba");
    assert_eq!(normalized, PathBuf::from("etc/passwd.rgba"));
    assert!(
        !normalized
            .components()
            .any(|component| component.as_os_str() == ".."),
        "no parent segment may survive: {normalized:?}"
    );
}

#[test]
fn normalize_preserves_absolute_roots() {
    use mp_platform::assets::normalize_asset_path;
    let absolute = std::env::temp_dir()
        .join("textures")
        .join("..")
        .join("font.rgba");
    let normalized = normalize_asset_path(Path::new("ignored"), &absolute.to_string_lossy());
    assert!(normalized.is_absolute());
    assert!(normalized.ends_with("font.rgba"));
}

#[test]
fn normalize_strips_windows_verbatim_prefix_and_handles_drive_references() {
    use mp_platform::assets::normalize_asset_path;
    assert_eq!(
        normalize_asset_path(
            Path::new(r"\\?\C:\proj\scenes"),
            r"..\assets\textures\a.rgba"
        ),
        PathBuf::from("C:/proj/assets/textures/a.rgba")
    );
    assert_eq!(
        normalize_asset_path(Path::new("/game/scenes"), r"C:\Windows\win.ini"),
        PathBuf::from("C:/Windows/win.ini")
    );
    assert_eq!(
        normalize_asset_path(Path::new("/game/scenes"), r"\\?\UNC\server\share\a.rgba"),
        PathBuf::from("//server/share/a.rgba")
    );
    assert_eq!(
        normalize_asset_path(Path::new("/game/scenes"), "//server/share/sub/../b.rgba"),
        PathBuf::from("//server/share/b.rgba")
    );
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-asset-paths-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn scene_relative_references_resolve_inside_the_root() {
    let root = Path::new("/game");
    let base = root.join("scenes");
    assert_eq!(
        resolve_within(root, &base, "../assets/textures/a.atlas.json").unwrap(),
        PathBuf::from("assets/textures/a.atlas.json")
    );
    assert_eq!(
        resolve_within(root, &base, "./../assets/fonts/f.msdf.json").unwrap(),
        PathBuf::from("assets/fonts/f.msdf.json")
    );
    // A root-relative base is accepted as-is.
    assert_eq!(
        resolve_within(root, Path::new("scenes"), "../assets/a.rgba").unwrap(),
        PathBuf::from("assets/a.rgba")
    );
    // Windows-authored separators clamp exactly like `/`.
    assert_eq!(
        resolve_within(root, &base, "..\\assets\\a.rgba").unwrap(),
        PathBuf::from("assets/a.rgba")
    );
}

#[test]
fn absolute_references_are_rejected() {
    let root = Path::new("/game");
    let base = root.join("scenes");
    for reference in [
        "/etc/passwd",
        "\\etc\\passwd",
        "C:\\Windows\\win.ini",
        "c:/Windows/win.ini",
        "//server/share/x.rgba",
    ] {
        assert_eq!(
            resolve_within(root, &base, reference),
            Err(AssetPathError::Absolute),
            "{reference} must be rejected"
        );
    }
}

#[test]
fn traversal_above_the_root_is_rejected() {
    let root = Path::new("/game");
    let base = root.join("scenes");
    for reference in ["../../etc/passwd", "..\\..\\Windows\\win.ini", "../../../x"] {
        assert_eq!(
            resolve_within(root, &base, reference),
            Err(AssetPathError::Escapes),
            "{reference} must be rejected"
        );
    }
    // A base that is itself outside the root cannot be re-anchored inside it.
    assert_eq!(
        resolve_within(Path::new("/game"), Path::new("/elsewhere"), "a.rgba"),
        Err(AssetPathError::Escapes)
    );
    // Nor may a relative base with `..` climb above the root.
    assert_eq!(
        resolve_within(root, Path::new("../scenes"), "a.rgba"),
        Err(AssetPathError::Escapes)
    );
}

#[test]
fn absolute_base_inside_the_root_is_stripped() {
    let dir = temp_dir("absolute-base");
    let root = dir.join("game");
    let base = root.join("scenes");
    std::fs::create_dir_all(&base).expect("scenes dir");
    std::fs::write(base.join("main.scene.json"), "{}").expect("scene");
    assert_eq!(
        resolve_within(&root, &base, "../assets/a.rgba").unwrap(),
        PathBuf::from("assets/a.rgba")
    );
    // The same reference is stable when the root is expressed in a different way.
    let root_with_dot = root.join(".");
    assert_eq!(
        resolve_within(&root_with_dot, &base, "../assets/a.rgba").unwrap(),
        PathBuf::from("assets/a.rgba")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_symlink_outside_the_root_is_rejected() {
    let dir = temp_dir("symlink");
    let root = dir.join("game");
    let outside = dir.join("outside");
    std::fs::create_dir_all(root.join("assets")).expect("assets dir");
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::fs::write(outside.join("secret.rgba"), "secret").expect("secret");
    let link = root.join("assets").join("leak.rgba");

    #[cfg(windows)]
    let link_res = std::os::windows::fs::symlink_file(outside.join("secret.rgba"), &link);
    #[cfg(unix)]
    let link_res = std::os::unix::fs::symlink(outside.join("secret.rgba"), &link);

    match link_res {
        Ok(()) => {}
        Err(err) if cfg!(windows) && err.raw_os_error() == Some(1314) => {
            if std::env::var_os("MP_REQUIRE_SYMLINKS").is_some() {
                panic!("MP_REQUIRE_SYMLINKS set but Windows symlink privilege error 1314");
            }
            eprintln!(
                "[SKIP] a_symlink_outside_the_root_is_rejected: Windows symlink privilege error 1314"
            );
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        Err(err) => panic!("could not create symlink {link:?}: {err}"),
    }
    use mp_platform::assets::{AssetSource, FsAssetSource};
    assert!(
        FsAssetSource::new(&root)
            .read_bytes(Path::new("assets/leak.rgba"))
            .is_err()
    );
    assert_eq!(
        resolve_within(&root, &root, "assets/leak.rgba"),
        Err(AssetPathError::Symlink)
    );
    // A symlink that stays inside the root is fine.
    let inside = root.join("assets").join("ok.rgba");
    std::fs::write(root.join("assets").join("real.rgba"), "real").expect("real");
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(root.join("assets").join("real.rgba"), &inside)
        .expect("internal symlink");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("assets").join("real.rgba"), &inside)
        .expect("internal symlink");
    assert_eq!(
        resolve_within(&root, &root, "assets/ok.rgba").unwrap(),
        PathBuf::from("assets/ok.rgba")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_target_is_not_an_error() {
    // Bake and snapshot resolve paths before they exist.
    let root = temp_dir("missing-target");
    assert_eq!(
        resolve_within(&root, &root, "assets/not-baked-yet.rgba").unwrap(),
        PathBuf::from("assets/not-baked-yet.rgba")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn project_root_is_found_from_a_nested_scene() {
    let dir = temp_dir("root-walk");
    let project = dir.join("game");
    let scenes = project.join("scenes");
    std::fs::create_dir_all(&scenes).expect("scenes dir");
    std::fs::write(project.join("mindpalace.toml"), "[project]\nname = \"g\"\n").expect("toml");
    let scene = scenes.join("main.scene.json");
    std::fs::write(&scene, "{}").expect("scene");

    let found = find_project_root(&scene).expect("project root");
    assert_eq!(
        found.canonicalize().unwrap(),
        project.canonicalize().unwrap(),
        "the scene walk must stop at the project, not the temp dir"
    );
    // A directory inside the project works too.
    assert_eq!(
        find_project_root(&scenes).map(|p| p.canonicalize().unwrap()),
        Some(project.canonicalize().unwrap())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_compiled_game_counts_as_a_project_root() {
    let dir = temp_dir("root-cargo");
    let project = dir.join("compiled");
    std::fs::create_dir_all(project.join("scenes")).expect("scenes dir");
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"g\"\n").expect("cargo");
    let scene = project.join("scenes").join("main.scene.json");
    std::fs::write(&scene, "{}").expect("scene");
    assert_eq!(
        find_project_root(&scene).map(|p| p.canonicalize().unwrap()),
        Some(project.canonicalize().unwrap())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_project_marker_yields_no_root() {
    let dir = temp_dir("root-none");
    let scene = dir.join("main.scene.json");
    std::fs::write(&scene, "{}").expect("scene");
    let found = find_project_root(&scene);
    assert_eq!(
        found, None,
        "no project marker above fixture must yield None, got {found:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn empty_filesystem_root_means_current_directory() {
    use mp_platform::assets::{AssetSource, FsAssetSource};
    let path = Path::new("Cargo.toml");
    assert_eq!(
        FsAssetSource::new("").read_bytes(path).unwrap(),
        std::fs::read(path).unwrap()
    );
}
