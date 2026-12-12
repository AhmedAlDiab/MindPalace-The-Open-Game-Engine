//! Locate the host binary for a compiled game project.
//!
//! `mp sim`, `mp snap` and `mp preview` re-run the project's own binary so
//! gameplay stays identical to the packaged app. This module only finds that
//! binary; it never builds or runs it.

use crate::cargo_manifest::CargoManifest;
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
    let root = CargoManifest::read(&directory.join("Cargo.toml")).ok()?;
    if let Some(package) = root.runner_package() {
        return Some((directory.to_path_buf(), package.to_owned()));
    }
    if is_engine_checkout(directory) {
        return None;
    }
    for member in root.workspace?.members {
        let manifest = directory.join(member).join("Cargo.toml");
        if let Ok(member) = CargoManifest::read(&manifest)
            && let Some(package) = member.runner_package()
        {
            return Some((directory.to_path_buf(), package.to_owned()));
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

#[cfg(test)]
#[path = "runner_tests.rs"]
mod runner_tests;
