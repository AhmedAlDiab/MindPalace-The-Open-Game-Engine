//! Cargo package resolution for `mp build web` (supports `cdylib+rlib` and workspace `--package`).

use std::path::{Path, PathBuf};

use super::error::{ErrorClass, Failure};
use crate::cargo_manifest::CargoManifest;

/// Resolved Cargo library package selected for a `wasm32-unknown-unknown` web build.
pub(crate) struct ResolvedCargoPackage {
    pub(crate) package: String,
    pub(crate) out_name: String,
    pub(crate) manifest_path: PathBuf,
    pub(crate) has_web_profile: bool,
}

struct Candidate {
    package: String,
    manifest_path: PathBuf,
    manifest: CargoManifest,
}

/// Resolve the target `cdylib` package from `<root>/Cargo.toml` or its workspace members.
pub(crate) fn resolve_package(
    root: &Path,
    requested_package: Option<&str>,
    lockfile: &Path,
) -> Result<ResolvedCargoPackage, Failure> {
    let root_manifest_path = root.join("Cargo.toml");
    if !root_manifest_path.is_file() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "{} is required for web builds",
                root_manifest_path.display()
            ),
        ));
    }
    let root_cargo = CargoManifest::read(&root_manifest_path)
        .map_err(|error| Failure::new(ErrorClass::Project, error.message))?;

    let mut candidates = Vec::new();
    let root_has_package = root_cargo.package.is_some();
    let root_is_cdylib = root_cargo.is_cdylib();
    let root_has_web_profile = root_cargo.has_web_profile();
    let workspace_members = root_cargo
        .workspace
        .as_ref()
        .map(|ws| ws.members.clone())
        .unwrap_or_default();

    if let Some(pkg) = root_cargo.package.as_ref() {
        candidates.push(Candidate {
            package: pkg.name.clone(),
            manifest_path: root_manifest_path.clone(),
            manifest: root_cargo,
        });
    }

    if !workspace_members.is_empty() {
        let member_dirs = crate::rust_tools::expand_workspace_members(root, &workspace_members);
        for dir in member_dirs {
            let member_manifest_path = dir.join("Cargo.toml");
            if member_manifest_path == root_manifest_path {
                continue;
            }
            if let Ok(member_cargo) = CargoManifest::read(&member_manifest_path)
                && let Some(pkg) = member_cargo.package.as_ref()
            {
                candidates.push(Candidate {
                    package: pkg.name.clone(),
                    manifest_path: member_manifest_path,
                    manifest: member_cargo,
                });
            }
        }
    }

    let mut cdylib_names: Vec<String> = candidates
        .iter()
        .filter(|c| c.manifest.is_cdylib())
        .map(|c| c.package.clone())
        .collect();
    cdylib_names.sort();
    cdylib_names.dedup();

    let selected = if let Some(req) = requested_package {
        let Some(found) = candidates.into_iter().find(|c| c.package == req) else {
            let hint = if cdylib_names.is_empty() {
                "no cdylib workspace members found".to_owned()
            } else {
                format!("available cdylib members: {}", cdylib_names.join(", "))
            };
            return Err(Failure::new(
                ErrorClass::Project,
                format!(
                    "workspace package `{req}` was not found under {}; {hint}",
                    root.display()
                ),
            ));
        };
        if !found.manifest.is_cdylib() {
            return Err(Failure::new(
                ErrorClass::Project,
                format!(
                    "{} must build a cdylib `[lib] crate-type = [\"cdylib\"]`",
                    found.manifest_path.display()
                ),
            ));
        }
        found
    } else if root_has_package && root_is_cdylib {
        candidates
            .into_iter()
            .find(|c| c.manifest_path == root_manifest_path)
            .ok_or_else(|| {
                Failure::new(
                    ErrorClass::Project,
                    format!(
                        "{} must declare [package] name",
                        root_manifest_path.display()
                    ),
                )
            })?
    } else if root_has_package {
        if !cdylib_names.is_empty() {
            return Err(Failure::new(
                ErrorClass::Project,
                format!(
                    "{} is not a cdylib; pass `--package <name>` (available cdylib members: {})",
                    root_manifest_path.display(),
                    cdylib_names.join(", ")
                ),
            ));
        }
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "{} must build a cdylib `[lib] crate-type = [\"cdylib\"]`",
                root_manifest_path.display()
            ),
        ));
    } else {
        let msg = if cdylib_names.is_empty() {
            format!(
                "virtual Cargo workspace at {} has no cdylib workspace members; add a `[lib] crate-type = [\"cdylib\"]` member and pass `--package <name>`",
                root.display()
            )
        } else {
            format!(
                "virtual Cargo workspace at {} requires `--package <name>`; available cdylib members: {}",
                root.display(),
                cdylib_names.join(", ")
            )
        };
        return Err(Failure::new(ErrorClass::Project, msg));
    };

    let package = selected.package;
    validate_package_name(&package)?;
    let out_name = selected
        .manifest
        .lib_name()
        .unwrap_or_else(|| package.replace('-', "_"));
    validate_out_name(&package, &out_name)?;

    let has_web_profile = selected.manifest.has_web_profile()
        || root_has_web_profile
        || lockfile
            .parent()
            .map(|dir| dir.join("Cargo.toml"))
            .filter(|ws| ws != &selected.manifest_path && ws != &root_manifest_path && ws.is_file())
            .and_then(|ws| CargoManifest::read(&ws).ok())
            .is_some_and(|ws| ws.has_web_profile());

    Ok(ResolvedCargoPackage {
        package,
        out_name,
        manifest_path: selected.manifest_path,
        has_web_profile,
    })
}

fn validate_package_name(package: &str) -> Result<(), Failure> {
    if package.is_empty()
        || !package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "Cargo package name `{package}` must contain only ASCII letters, digits, '-' or '_'"
            ),
        ));
    }
    Ok(())
}

fn validate_out_name(package: &str, out_name: &str) -> Result<(), Failure> {
    let Some(first) = out_name.chars().next() else {
        return Err(Failure::new(
            ErrorClass::Project,
            "Cargo package name is empty",
        ));
    };
    if !(first.is_ascii_alphabetic() || first == '_')
        || !out_name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("Cargo package name `{package}` cannot form a safe wasm output name"),
        ));
    }
    Ok(())
}
