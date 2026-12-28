use std::path::{Path, PathBuf};

use mp_platform::assets::{AssetPathError, AssetSource, FsAssetSource, resolve_within};

fn fixture(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mp-asset-links-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[cfg(unix)]
fn link(target: &Path, at: &Path, _directory: bool) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn link(target: &Path, at: &Path, directory: bool) -> std::io::Result<()> {
    if directory {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    }
}

fn create_link(target: &Path, at: &Path, directory: bool) -> bool {
    match link(target, at, directory) {
        Ok(()) => true,
        Err(error) if cfg!(windows) && error.raw_os_error() == Some(1314) => {
            if std::env::var_os("MP_REQUIRE_SYMLINKS").is_some() {
                panic!("MP_REQUIRE_SYMLINKS set but Windows symlink privilege error 1314");
            }
            eprintln!("[SKIP] asset_symlinks: Windows symlink privilege error 1314");
            false
        }
        Err(error) => panic!("could not create symlink {at:?}: {error}"),
    }
}

#[test]
fn missing_leaf_does_not_hide_escaping_or_dangling_directory_links() {
    let root = fixture("missing-leaf");
    let game = root.join("game");
    let outside = root.join("outside");
    std::fs::create_dir_all(game.join("assets")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let escape = game.join("assets/escape");
    if !create_link(&outside, &escape, true) {
        let _ = std::fs::remove_dir_all(root);
        return;
    }
    assert_eq!(
        resolve_within(&game, &game, "assets/escape/not-yet.rgba"),
        Err(AssetPathError::Symlink)
    );
    let dangling = game.join("assets/dangling");
    link(&root.join("absent-target"), &dangling, true).unwrap();
    assert_eq!(
        resolve_within(&dangling.join("missing"), Path::new(""), "x"),
        Err(AssetPathError::Symlink)
    );
    link(&game.join("assets"), &game.join("internal"), true).unwrap();
    assert!(resolve_within(&game, &game, "internal/missing").is_ok());
    let cycle = game.join("cycle");
    link(&cycle, &cycle, true).unwrap();
    assert_eq!(
        resolve_within(&game, &game, "cycle/x"),
        Err(AssetPathError::Symlink)
    );
    assert_eq!(
        resolve_within(&game, &game, "assets/dangling/child.rgba"),
        Err(AssetPathError::Symlink)
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn dangling_file_links_and_missing_ordinary_components_are_distinguished() {
    let root = fixture("dangling-file");
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let dangling = root.join("assets/dangling.rgba");
    if !create_link(&root.join("missing-target"), &dangling, false) {
        let _ = std::fs::remove_dir_all(root);
        return;
    }
    assert_eq!(
        resolve_within(&root, &root, "assets/dangling.rgba"),
        Err(AssetPathError::Symlink)
    );
    assert_eq!(
        resolve_within(&root, &root, "assets/missing/deep.rgba").unwrap(),
        PathBuf::from("assets/missing/deep.rgba")
    );
    assert_eq!(
        FsAssetSource::new(&root)
            .read_bytes(Path::new("assets/missing.rgba"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn canonical_and_original_roots_resolve_in_both_directions() {
    let root = fixture("canonical");
    let canonical = root.canonicalize().unwrap();
    for (a, b) in [(&canonical, &root), (&root, &canonical)] {
        assert_eq!(
            resolve_within(a, b, "a"),
            Ok(PathBuf::from("a")),
            "root={a:?} base={b:?} canonical={canonical:?}"
        );
    }
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn equivalent_existing_base_resolves_nested_relative_path() {
    let root = fixture("nested");
    let real = root.join("real");
    std::fs::create_dir_all(real.join("nested")).unwrap();
    let alias = root.join("alias");
    if create_link(&real, &alias, true) {
        assert_eq!(
            resolve_within(&real, &alias.join("nested"), "a"),
            Ok(PathBuf::from("nested/a"))
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn canonical_fallback_rejects_external_base() {
    let root = fixture("external-base");
    assert_eq!(
        resolve_within(&root, root.parent().unwrap(), "a"),
        Err(AssetPathError::Escapes)
    );
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn virtual_namespace_never_consults_host_filesystem() {
    assert_eq!(
        resolve_within(Path::new(""), Path::new("scenes"), "../assets/a.rgba").unwrap(),
        PathBuf::from("assets/a.rgba")
    );
}
