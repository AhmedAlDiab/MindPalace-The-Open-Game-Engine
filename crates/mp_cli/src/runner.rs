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
    // then walk upward to the **nearest** `Cargo.toml`. A scene file lives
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
    // Only the directory the search started in may expand `[workspace]
    // members`. An ancestor workspace root belongs to a different project: a
    // scene with no manifest of its own that sits anywhere inside the engine
    // checkout must not resolve to `examples/m2_arcade`.
    let origin = directory.clone();
    loop {
        if let Some(found) = runner_in_directory(&directory, directory == origin) {
            return Some(found);
        }
        // The nearest manifest is the project boundary: a data-only project
        // that lives inside the engine checkout must not resolve to a member
        // of the engine workspace above it.
        if directory.join("Cargo.toml").is_file() {
            return None;
        }
        if !directory.pop() {
            return None;
        }
    }
}

/// Match one package (`[[bin]]` + `mp_runner`) in `directory`.
///
/// The workspace-member scan runs only when `scan_members` is set, which the
/// caller passes for the directory the search started in.
fn runner_in_directory(directory: &Path, scan_members: bool) -> Option<(PathBuf, String)> {
    let text = std::fs::read_to_string(directory.join("Cargo.toml")).ok()?;
    if has_runner_dependency(&text)
        && text.contains("[[bin]]")
        && let Some(package) = first_package_name(&text)
    {
        return Some((directory.to_path_buf(), package));
    }
    if scan_members && text.contains("[workspace]") {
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
    fn workspace_layout_returns_the_host_package() {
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
    fn a_relative_path_never_reads_the_caller_manifest() {
        let dir = scratch("relative");
        let nested = dir.join("plain/scenes");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(compiled_runner(&nested).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scene_file_resolves_to_its_project_binary() {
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
    fn a_manifest_less_scene_never_resolves_into_an_ancestor_workspace() {
        // Shape of the engine checkout: a workspace root with no `[package]`
        // that lists a game example as a member.
        let dir = scratch("engine-checkout");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\n    \"crates/mp_runner\",\n    \"examples/m2_arcade\",\n]\n",
        )
        .unwrap();
        let example = dir.join("examples/m2_arcade");
        std::fs::create_dir_all(example.join("scenes")).unwrap();
        std::fs::write(
            example.join("Cargo.toml"),
            "[package]\nname = \"m2_arcade\"\n\n[[bin]]\nname = \"m2_arcade\"\n\n[dependencies]\nmp_runner = { path = \"x\" }\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("docs/scenes")).unwrap();
        let stray = dir.join("docs/scenes/stray.scene.json");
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
}
