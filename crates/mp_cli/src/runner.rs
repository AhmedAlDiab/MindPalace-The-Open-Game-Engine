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
    let mut directory = if input.is_file() {
        input.parent()?.to_path_buf()
    } else {
        input.to_path_buf()
    };
    // Walk up from the target. Relative paths are made absolute first so that
    // popping a relative path never reaches "" (which would read the caller's
    // `Cargo.toml` by accident). The walk stops at `stop`: once we have read
    // the target's own `Cargo.toml` without a match we do not go above it,
    // otherwise a data-only project that lives inside the engine checkout
    // (e.g. `<engine>/../tmp/game`) would resolve to the engine workspace.
    if directory.is_relative() {
        directory = std::env::current_dir().ok()?.join(directory);
    }
    let stop = directory.clone();
    loop {
        let manifest_path = directory.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest_path) {
            if has_runner_dependency(&text) && text.contains("[[bin]]") {
                if let Some(package) = first_package_name(&text) {
                    return Some((directory.clone(), package));
                }
            }
            if text.contains("[workspace]") {
                for member in workspace_members(&text) {
                    let manifest = directory.join(&member).join("Cargo.toml");
                    let Ok(member_text) = std::fs::read_to_string(&manifest) else {
                        continue;
                    };
                    if has_runner_dependency(&member_text) && member_text.contains("[[bin]]") {
                        if let Some(package) = first_package_name(&member_text) {
                            return Some((directory.clone(), package));
                        }
                    }
                }
            }
        }
        if manifest_path.is_file() || directory == stop {
            return None;
        }
        if !directory.pop() || directory.as_os_str().is_empty() {
            return None;
        }
    }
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
}
