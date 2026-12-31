use std::sync::Arc;

use mp_runtime::GameApp;

use super::{BASE, VirtualScenes, app, plugin, step};

#[test]
fn no_source_rejects_without_starting_a_transition() {
    let script = plugin(
        r#"assert(mp.scene_load('next.json') == false)
        assert(mp.scene_push('next.json') == false)
        assert(mp.scene_pop() == false)"#,
    );
    let mut game =
        GameApp::from_scene_with_plugin(serde_json::from_str(BASE).unwrap(), 7, &script).unwrap();
    step(&mut game, 1);
    assert!(game.push_scene("native.json"));
    step(&mut game, 2);
    assert!(game.take_scene_error().unwrap().contains("asset source"));
}

#[test]
fn invalid_original_components_types_and_arity_never_replace_work() {
    let assets = Arc::new(VirtualScenes::default());
    let mut game = app(
        assets.clone(),
        r#"
        local function reject(request)
            assert(request() == false and request(nil) == false)
            assert(request('ok.json', nil) == false)
            for _, path in ipairs({false, 123, {}, function() end,
                '', '.', '..', '.json', 'dir/.json', 'x.JSON', 'x.json.txt', 'x',
                '/x.json', 'C:x.json', 'C:/x.json', 'dir/x:y.json', '//host/x.json',
                '\\\\host\\x.json', 'dir\\x.json', 'a//b.json', 'dir/./x.json',
                './x.json', '../x.json', 'dir/../x.json', 'x.json/',
                'x' .. string.char(0) .. '.json', string.char(255) .. '.json',
                string.rep('a', 1020) .. '.json', string.rep('é', 510) .. '.json'}) do
                assert(request(path) == false)
            end
        end
        reject(mp.scene_push)
        reject(mp.scene_load)
        assert(mp.scene_push('good.json'))
        reject(mp.scene_load)"#,
    );
    step(&mut game, 1);
    assert_eq!(game.scene_depth(), 2);
    assert_eq!(*assets.0.lock().unwrap(), ["good.json"]);
    assert!(game.take_scene_error().is_none());
}

#[test]
fn virtual_paths_accept_exactly_1024_bytes_without_host_lookup() {
    // This single component exceeds ordinary host filesystem limits.
    let assets = Arc::new(VirtualScenes::default());
    let mut game = app(
        assets.clone(),
        r#"
        local path = string.rep('é', 509) .. 'x.json'
        assert(#path == 1024)
        if n == 1 then
            assert(mp.scene_push(path) == true)
        elseif n == 2 then
            assert(mp.scene_load(path) == true)
            assert(mp.scene_load('z' .. path) == false)
        end"#,
    );
    step(&mut game, 1);
    assert_eq!(game.scene_depth(), 2);
    step(&mut game, 2);
    assert_eq!(assets.0.lock().unwrap().len(), 1);
    for n in 3..=60 {
        step(&mut game, n);
    }
    let path = format!("{}x.json", "é".repeat(509));
    assert_eq!(*assets.0.lock().unwrap(), [path.clone(), path]);
    assert_eq!(game.scene_depth(), 1);
    assert_eq!(game.scene_revision(), 2);
    assert!(game.take_scene_error().is_none());
}

#[test]
fn fs_asset_source_rejects_missing_root_backed_scene_load() {
    use std::fs;
    use std::path::PathBuf;

    use mp_platform::FsAssetSource;

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let root =
        std::env::temp_dir().join(format!("mp-script-scenes-missing-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir(&root).unwrap();
    let fixture = Fixture(root);
    let mut game = app(
        Arc::new(FsAssetSource::new(&fixture.0)),
        r#"
        if n == 1 then
            assert(mp.scene_load('missing.json') == false)
        end"#,
    );
    step(&mut game, 1);
    assert_eq!(game.scene_depth(), 1);
    assert_eq!(game.scene_revision(), 0);
}

#[cfg(unix)]
#[test]
fn filesystem_links_are_checked_at_request_and_again_at_commit() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use mp_platform::FsAssetSource;

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let dir = std::env::temp_dir().join(format!("mp-script-scenes-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fixture = Fixture(dir);
    let root = fixture.0.join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("inside.json"), super::NEXT).unwrap();
    let outside = fixture.0.join("outside.json");
    fs::write(&outside, super::NEXT).unwrap();
    symlink(&outside, root.join("escape.json")).unwrap();
    symlink(&fixture.0, root.join("escape")).unwrap();
    let link = root.join("link.json");
    symlink("inside.json", &link).unwrap();
    let mut game = app(
        Arc::new(FsAssetSource::new(&root)),
        r#"
        if n == 1 then
            assert(mp.scene_push('escape.json') == false)
            assert(mp.scene_load('escape/outside.json') == false)
            assert(mp.scene_load('link.json') == true)
            assert(mp.scene_load('escape.json') == false)
        elseif n == 61 then
            assert(mp.scene_push('inside.json'))
        end"#,
    );
    step(&mut game, 1);
    assert!(game.take_scene_error().is_none());
    fs::remove_file(&link).unwrap();
    symlink(&outside, &link).unwrap();
    for n in 2..=60 {
        step(&mut game, n);
    }
    let error = game
        .take_scene_error()
        .expect("link retargeted before swap");
    // Distinguish the loader's resolve_within check from FsAssetSource's read guard.
    assert!(error.contains("resolves through a symlink"), "{error}");
    assert_eq!(game.scene_revision(), 0);
    assert_eq!(game.scene_depth(), 1);
    step(&mut game, 61);
    assert_eq!(game.scene_depth(), 2);
    assert!(game.take_scene_error().is_none());
}
