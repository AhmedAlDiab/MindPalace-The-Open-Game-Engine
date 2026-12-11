//! Locate the host binary for a compiled game project.
//!
//! `mp sim`, `mp snap` and `mp preview` re-run the project's own binary so
//! gameplay stays identical to the packaged app. This module only finds that
//! binary; it never builds or runs it.

use std::path::{Path, PathBuf};

/// Locate the host binary package for a compiled project.
///
/// Two layouts exist:
/// * one package: the manifest has both `[[bin]]` and the `mp_runner`
///   dependency, so the package in that file is the binary;
/// * a workspace (`mp new --template rust`): the root is the `cdylib` and the
///   binary lives in `host/`, so the workspace root is returned together with
///   the host package name and `cargo run -p <host>` resolves the bin.
///
/// The check requires `[[bin]]`, so the engine workspace (which lists
/// `crates/mp_runner` as a member) is never mistaken for a game project.
pub fn compiled_runner(input: &Path) -> Option<(PathBuf, String)> {
    // Start at the input itself (a directory) or its parent (a scene file),
    // then walk upward to the **nearest** project boundary. A scene file lives
    // below its project root (`examples/m2_arcade/scenes/game.scene.json`), so
    // the walk must not stop at `input.parent()` on the first step.
    let start = if input.is_file() {
        input.parent()?.to_path_buf()
    } else {
        input.to_path_buf()
    };
    // Relative paths are made absolute first so that popping never reaches ""
    // (which would read the caller's `Cargo.toml` by accident).
    let mut directory = if start.is_relative() {
        std::env::current_dir().ok()?.join(start)
    } else {
        start
    };
    loop {
        let manifest = directory.join("Cargo.toml");
        if !manifest.is_file() {
            // A data-only project (`mindpalace.toml`, no manifest) is a
            // boundary of its own: it never borrows a parent workspace.
            if directory.join("mindpalace.toml").is_file() {
                return None;
            }
            if !directory.pop() {
                return None;
            }
            continue;
        }
        // The nearest manifest is the project boundary: always stop after
        // checking it, so a game inside another workspace cannot resolve to a
        // member of that workspace.
        return runner_in_directory(&directory);
    }
}

/// Match one package (`[[bin]]` + `mp_runner`) in the manifest of `directory`,
/// or the host package of a project workspace.
///
/// The workspace-member scan runs only for a project workspace: the MindPalace
/// engine checkout lists game examples as members, and it must never answer
/// for a scene that has no manifest of its own.
fn runner_in_directory(directory: &Path) -> Option<(PathBuf, String)> {
    let text = std::fs::read_to_string(directory.join("Cargo.toml")).ok()?;
    if has_runner_dependency(&text)
        && text.contains("[[bin]]")
        && let Some(package) = first_package_name(&text)
    {
        return Some((directory.to_path_buf(), package));
    }
    if text.contains("[workspace]") && !is_engine_checkout(directory) {
        for member in workspace_members(&text) {
            let manifest = directory.join(&member).join("Cargo.toml");
            let Ok(member_text) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            if has_runner_dependency(&member_text)
                && member_text.contains("[[bin]]")
                && let Some(package) = first_package_name(&member_text)
            {
                return Some((directory.to_path_buf(), package));
            }
        }
    }
    None
}

/// True for the MindPalace engine checkout root, recognised by
/// `crates/mp_player/Cargo.toml`, a crate that only the engine workspace
/// contains. Such a root never answers a scene with its own members.
fn is_engine_checkout(directory: &Path) -> bool {
    directory
        .join("crates")
        .join("mp_player")
        .join("Cargo.toml")
        .is_file()
}

/// A manifest belongs to a compiled game only when it depends on
/// `mp_runner` under `[dependencies]`, `target.*.dependencies` or `[dev-dependencies]`.
/// The engine workspace lists `crates/mp_runner` as a member but does not depend
/// on it, so it must never match.
fn manifest_depends_on_runner(manifest: &str) -> bool {
    let mut in_deps = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            let sec = line.trim_matches(|c| c == '[' || c == ']');
            in_deps = sec == "dependencies"
                || sec.ends_with(".dependencies")
                || sec == "dev-dependencies";
            continue;
        }
        if in_deps {
            let key = line.split('=').next().map(str::trim).unwrap_or("");
            if key == "mp_runner" {
                return true;
            }
        }
    }
    false
}

fn has_runner_dependency(manifest: &str) -> bool {
    manifest_depends_on_runner(manifest)
}

/// First `name = "..."` line of a manifest.
fn first_package_name(manifest: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let line = line.trim();
        line.strip_prefix("name")
            .and_then(|rest| rest.trim_start().strip_prefix('='))
            .map(|rest| rest.trim().trim_matches('"').to_owned())
    })
}

/// Parse `members = ["a", "b"]`, including the multi-line form.
///
/// Members are matched as literal paths, never as globs.
fn workspace_members(manifest: &str) -> Vec<String> {
    let mut members = Vec::new();
    let mut in_list = false;
    for line in manifest.lines() {
        let line = line.trim();
        if !in_list {
            let Some(rest) = line.strip_prefix("members") else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            let rest = rest.trim();
            let Some(inner) = rest.strip_prefix('[') else {
                continue;
            };
            if let Some(inner) = inner.strip_suffix(']') {
                push_members(inner, &mut members);
            } else {
                push_members(inner, &mut members);
                in_list = true;
            }
            continue;
        }
        if let Some(inner) = line.strip_suffix(']') {
            push_members(inner, &mut members);
            in_list = false;
        } else {
            push_members(line, &mut members);
        }
    }
    members
}

fn push_members(text: &str, out: &mut Vec<String>) {
    for part in text.split(',') {
        let name = part.trim().trim_matches('"').trim_matches('\'');
        if !name.is_empty() {
            out.push(name.to_owned());
        }
    }
}

#[cfg(test)]
mod runner_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mp-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
        let dir = scratch("workspace");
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
        assert_eq!(
            compiled_runner(&dir),
            Some((dir.clone(), "game-host".to_owned()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scene_in_a_rust_template_workspace_resolves_the_host_package() {
        // Shape of `mp new --template rust`: the root is a package workspace
        // and the scene lives in `scenes/` beside `core/` and `host/`.
        let dir = scratch("workspace-scene");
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
    fn a_relative_path_never_reads_the_caller_manifest() {
        let dir = scratch("relative");
        let nested = dir.join("plain/scenes");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(compiled_runner(&nested).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_single_package_example_resolves_its_game_binary() {
        // Shape of `examples/m2_arcade`: the project root is one package and
        // the scene sits in `scenes/` below it.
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

    /// Shape of the engine checkout: a workspace root with no `[package]`
    /// that lists `crates/mp_player` and a game example as members.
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
}
