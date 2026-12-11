//! Unit tests for [`crate::runner`], kept out of the source file so the
//! dispatch logic stays short and reviewable.

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Shape of `mp new --template rust`: a package workspace whose binary lives
/// in `host/` and whose library lives in `core/`.
fn rust_template_workspace(name: &str) -> PathBuf {
    let dir = scratch(name);
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"game\"\n\n[workspace]\nmembers = [\"core\", \"host\"]\n\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("core")).unwrap();
    std::fs::write(
        dir.join("core/Cargo.toml"),
        "[package]\nname = \"game-core\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("host")).unwrap();
    std::fs::write(
        dir.join("host/Cargo.toml"),
        "[package]\nname = \"game-host\"\n\n[[bin]]\nname = \"game\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
    )
    .unwrap();
    dir
}

/// Shape of the engine checkout: a workspace root with no `[package]` that
/// lists `crates/mp_player` and a game example as members.
fn engine_checkout(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\n    \"crates/mp_player\",\n    \"examples/m2_arcade\",\n]\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("crates/mp_player/src")).unwrap();
    std::fs::write(
        dir.join("crates/mp_player/Cargo.toml"),
        "[package]\nname = \"mp_player\"\n",
    )
    .unwrap();
    let example = dir.join("examples/m2_arcade");
    std::fs::create_dir_all(example.join("scenes")).unwrap();
    std::fs::write(
        example.join("Cargo.toml"),
        "[package]\nname = \"m2_arcade\"\n\n[[bin]]\nname = \"m2_arcade\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("dp2/scenes")).unwrap();
    (dir, example)
}

#[test]
fn single_package_layout_is_found() {
    let dir = scratch("single");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"solo\"\n\n[[bin]]\nname = \"solo\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
    )
    .unwrap();
    assert_eq!(
        compiled_runner(&dir),
        Some((dir.clone(), "solo".to_owned()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rust_template_workspace_resolves_the_host_package() {
    let dir = rust_template_workspace("workspace");
    assert_eq!(
        compiled_runner(&dir),
        Some((dir.clone(), "game-host".to_owned()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scene_in_a_rust_template_workspace_resolves_the_host_package() {
    // The scene lives in `scenes/` beside `core/` and `host/`.
    let dir = rust_template_workspace("workspace-scene");
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let scene = scenes.join("x.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert_eq!(
        compiled_runner(&scene),
        Some((dir.clone(), "game-host".to_owned())),
        "a scene below a rust-template workspace must resolve its host member"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_members_are_literal_paths_not_globs() {
    let dir = scratch("glob");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"game\"\n\n[workspace]\nmembers = [\"games/*\"]\n\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("games/g1")).unwrap();
    std::fs::write(
        dir.join("games/g1/Cargo.toml"),
        "[package]\nname = \"game-host\"\n\n[[bin]]\nname = \"game\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
    )
    .unwrap();
    assert!(
        compiled_runner(&dir).is_none(),
        "a glob member is matched as a literal path, so it never resolves"
    );

    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"game\"\n\n[workspace]\nmembers = [\"games/g1\"]\n\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    assert_eq!(
        compiled_runner(&dir),
        Some((dir.clone(), "game-host".to_owned())),
        "the literal member path resolves"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_relative_path_never_reads_the_caller_manifest() {
    let dir = scratch("relative");
    let nested = dir.join("plain/scenes");
    std::fs::create_dir_all(&nested).unwrap();
    assert!(compiled_runner(&nested).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_single_package_example_resolves_its_game_binary() {
    // Shape of `examples/m2_arcade`: the project root is one package and the
    // scene sits in `scenes/` below it.
    let dir = scratch("scene-file");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"m2_arcade\"\n\n[[bin]]\nname = \"m2_arcade\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
    )
    .unwrap();
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let scene = scenes.join("game.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert_eq!(
        compiled_runner(&scene),
        Some((dir.clone(), "m2_arcade".to_owned())),
        "a scene file must walk up to its project root"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn manifest_without_a_bin_is_skipped() {
    let dir = scratch("nobin");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/mp_runner\"]\n",
    )
    .unwrap();
    assert!(compiled_runner(&dir).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_manifest_less_scene_inside_the_engine_checkout_returns_none() {
    let (dir, example) = engine_checkout("engine-nested");
    let stray = dir.join("dp2/scenes/main.scene.json");
    std::fs::write(&stray, "{}").unwrap();
    assert!(
        compiled_runner(&stray).is_none(),
        "a manifest-less scene must not dispatch to a workspace member"
    );
    // The example's own scene still finds the game binary.
    let scene = example.join("scenes/game.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert_eq!(
        compiled_runner(&scene),
        Some((example.clone(), "m2_arcade".to_owned()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_manifest_less_scene_at_the_engine_checkout_root_returns_none() {
    let (dir, _example) = engine_checkout("engine-root");
    let probe = dir.join("rootprobe.scene.json");
    std::fs::write(&probe, "{}").unwrap();
    assert!(
        compiled_runner(&probe).is_none(),
        "the engine workspace must never answer for a scene"
    );
    assert!(
        compiled_runner(&dir).is_none(),
        "the engine checkout directory must not resolve to a member"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_data_only_project_never_borrows_a_parent_workspace() {
    let (dir, _example) = engine_checkout("data-only");
    let project = dir.join("dp2");
    std::fs::write(
        project.join("mindpalace.toml"),
        "[project]\nname = \"dp2\"\n",
    )
    .unwrap();
    let scene = project.join("scenes/main.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert!(
        compiled_runner(&scene).is_none(),
        "a data-only project is a boundary of its own"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
