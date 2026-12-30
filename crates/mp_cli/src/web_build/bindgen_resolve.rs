//! Resolve the exact wasm-bindgen version pinned by Cargo.toml/Cargo.lock.

use std::collections::BTreeSet;
use std::path::Path;

use super::error::{ErrorClass, Failure};

pub(crate) fn resolve_required_version(
    root: &Path,
    package_manifest: &Path,
) -> Result<String, Failure> {
    let text = std::fs::read_to_string(package_manifest).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("could not read {}: {error}", package_manifest.display()),
        )
    })?;
    let cargo: toml::Value = toml::from_str(&text).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("invalid {}: {error}", package_manifest.display()),
        )
    })?;
    let root_manifest = root.join("Cargo.toml");
    let root_cargo = if package_manifest != root_manifest && root_manifest.is_file() {
        std::fs::read_to_string(&root_manifest)
            .ok()
            .and_then(|s| toml::from_str::<toml::Value>(&s).ok())
    } else {
        None
    };
    let dependency = find_dependency(&cargo)
        .or_else(|| root_cargo.as_ref().and_then(find_dependency))
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Project,
                "Cargo.toml must declare a `wasm-bindgen` dependency in [dependencies], \
                 [target.*.dependencies], or [workspace.dependencies]",
            )
        })?;
    let mut fallback = version_spec(dependency);
    if fallback.is_none() && uses_workspace(dependency) {
        fallback = workspace_version(root);
    }
    let lockfile = crate::rust_tools::owning_lockfile(root).ok_or_else(|| {
        Failure::new(
            ErrorClass::Project,
            format!(
                "no Cargo.lock found for {}; generate it with `cargo generate-lockfile`",
                root.display()
            ),
        )
    })?;
    let lock_text = std::fs::read_to_string(&lockfile).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("could not read {}: {error}", lockfile.display()),
        )
    })?;
    let lock: toml::Value = toml::from_str(&lock_text).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("invalid {}: {error}", lockfile.display()),
        )
    })?;
    let versions = lock_versions(&lock);
    match versions.len() {
        1 => Ok(versions.into_iter().next().unwrap_or_default()),
        count if count > 1 => {
            let list: Vec<&str> = versions.iter().map(String::as_str).collect();
            Err(Failure::new(
                ErrorClass::Bindgen,
                format!(
                    "Cargo.lock contains multiple wasm-bindgen versions ({}); pin exactly one",
                    list.join(", ")
                ),
            ))
        }
        _ => resolve_from_spec(fallback.as_deref()),
    }
}

fn resolve_from_spec(spec: Option<&str>) -> Result<String, Failure> {
    let Some(raw) = spec else {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            "cannot resolve an exact wasm-bindgen version from Cargo.toml or Cargo.lock",
        ));
    };
    match normalize_spec(raw) {
        Some(version) => Ok(version),
        None => Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "cannot resolve an exact wasm-bindgen version from dependency spec `{raw}`; \
                 pin an exact x.y.z version"
            ),
        )),
    }
}

fn find_dependency(cargo: &toml::Value) -> Option<&toml::Value> {
    if let Some(dependency) = cargo
        .get("dependencies")
        .and_then(|dependencies| dependencies.get("wasm-bindgen"))
    {
        return Some(dependency);
    }
    if let Some(targets) = cargo.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            if let Some(dependency) = target
                .get("dependencies")
                .and_then(|dependencies| dependencies.get("wasm-bindgen"))
            {
                return Some(dependency);
            }
        }
    }
    cargo
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(|dependencies| dependencies.get("wasm-bindgen"))
}

fn version_spec(dependency: &toml::Value) -> Option<String> {
    match dependency {
        toml::Value::String(value) => Some(value.clone()),
        _ => dependency
            .get("version")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
    }
}

fn uses_workspace(dependency: &toml::Value) -> bool {
    dependency.get("workspace").and_then(toml::Value::as_bool) == Some(true)
}

fn workspace_version(root: &Path) -> Option<String> {
    let mut directory = Some(root);
    while let Some(dir) = directory {
        let manifest = dir.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest)
            && let Ok(value) = text.parse::<toml::Value>()
            && let Some(dependency) = value
                .get("workspace")
                .and_then(|workspace| workspace.get("dependencies"))
                .and_then(|dependencies| dependencies.get("wasm-bindgen"))
            && let Some(spec) = version_spec(dependency)
        {
            return Some(spec);
        }
        directory = dir.parent();
    }
    None
}

fn lock_versions(lock: &toml::Value) -> BTreeSet<String> {
    let mut versions = BTreeSet::new();
    if let Some(packages) = lock.get("package").and_then(toml::Value::as_array) {
        for package in packages {
            if package.get("name").and_then(toml::Value::as_str) != Some("wasm-bindgen") {
                continue;
            }
            if let Some(version) = package.get("version").and_then(toml::Value::as_str) {
                let version = version.trim();
                if !version.is_empty() {
                    versions.insert(version.to_owned());
                }
            }
        }
    }
    versions
}

fn normalize_spec(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    Some(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_spec_requires_three_component_semver() {
        assert_eq!(normalize_spec("0.2.130").as_deref(), Some("0.2.130"));
        assert_eq!(normalize_spec("=0.2.130").as_deref(), Some("0.2.130"));
        for bad in ["0.2", "=0.2", "0", "^0.2.130", "0.2.130.1", "0.2.x", ""] {
            assert_eq!(normalize_spec(bad), None, "expected None for `{bad}`");
        }
    }

    #[test]
    fn resolve_from_spec_rejects_two_component_pin() {
        let err = resolve_from_spec(Some("0.2")).unwrap_err();
        assert_eq!(err.class, ErrorClass::Bindgen);
        assert!(err.message.contains("x.y.z"));
        assert_eq!(resolve_from_spec(Some("=0.2.130")).unwrap(), "0.2.130");
    }
}
