//! Cargo fields used to select an Android library or a compiled host runner.
use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::CliError;

#[derive(Deserialize)]
pub(crate) struct CargoManifest {
    pub package: Option<Package>,
    pub workspace: Option<Workspace>,
    #[serde(default)]
    lib: Library,
    #[serde(default)]
    bin: Vec<toml::Table>,
    #[serde(flatten)]
    deps: Dependencies,
    #[serde(default)]
    target: BTreeMap<String, Dependencies>,
    #[serde(default)]
    profile: BTreeMap<String, toml::Value>,
    #[serde(default)]
    features: BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
pub(crate) struct Package {
    pub name: String,
}

#[derive(Deserialize)]
pub(crate) struct Workspace {
    #[serde(default)]
    pub members: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Library {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "crate-type")]
    crate_types: Vec<String>,
}

#[derive(Deserialize)]
struct Dependencies {
    #[serde(default)]
    dependencies: toml::Table,
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: toml::Table,
}

impl Dependencies {
    fn includes_runner(&self) -> bool {
        self.dependencies
            .iter()
            .chain(&self.dev_dependencies)
            .any(|(name, spec)| {
                matches!(
                    spec.get("package")
                        .and_then(toml::Value::as_str)
                        .unwrap_or(name),
                    "mindpalace-runner" | "mp_runner"
                )
            })
    }
}

impl CargoManifest {
    pub fn read(path: &Path) -> Result<Self, CliError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", path.display()))
        })?;
        toml::from_str::<Self>(&text)
            .map_err(|error| CliError::validation(format!("invalid {}: {error}", path.display())))
    }

    pub fn is_cdylib(&self) -> bool {
        self.lib.crate_types.iter().any(|kind| kind == "cdylib")
    }

    pub fn lib_name(&self) -> Option<String> {
        self.lib
            .name
            .clone()
            .or_else(|| self.package.as_ref().map(|p| p.name.replace('-', "_")))
    }

    pub fn has_web_profile(&self) -> bool {
        self.profile.contains_key("web")
    }

    /// Return `true` when `Cargo.toml` declares a `[features]` entry named `name`.
    pub fn has_feature(&self, name: &str) -> bool {
        self.features.contains_key(name)
    }

    /// Return the first `[[bin]]` name for the runner package, falling back to package name.
    pub fn runner_bin_name(&self) -> Option<&str> {
        let pkg = self.runner_package()?;
        self.bin
            .iter()
            .find_map(|table| table.get("name").and_then(toml::Value::as_str))
            .or(Some(pkg))
    }

    pub fn runner_package(&self) -> Option<&str> {
        let name = &self.package.as_ref()?.name;
        let has_runner =
            self.deps.includes_runner() || self.target.values().any(Dependencies::includes_runner);
        (!self.bin.is_empty() && has_runner).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_the_real_package_and_targets_despite_decoys() {
        let text = "[workspace.package]\nname = 'decoy'\n[package]\nname = 'game'\n# cdylib and [[bin]]\n[dependencies]\nmp_runner = '1'\n";
        let manifest: CargoManifest = toml::from_str(text).unwrap();
        assert!(!manifest.is_cdylib());
        assert_eq!(manifest.runner_package(), None);
        let real = format!("{text}\n[lib]\ncrate-type = ['cdylib']\n[[bin]]\nname = 'host'\n");
        let manifest: CargoManifest = toml::from_str(&real).unwrap();
        assert!(manifest.is_cdylib());
        assert_eq!(manifest.runner_package(), Some("game"));
    }

    #[test]
    fn recognizes_renamed_mindpalace_runner_package() {
        let text = "[package]\nname = 'game'\n[[bin]]\nname = 'host'\n[dependencies]\nmp_runner = { package = 'mindpalace-runner', path = 'x' }\n";
        let manifest: CargoManifest = toml::from_str(text).unwrap();
        assert_eq!(manifest.runner_package(), Some("game"));
    }

    #[test]
    fn accepts_cdylib_with_rlib_and_custom_lib_name() {
        let text = "[package]\nname = 'my-game'\n[lib]\nname = 'custom_game'\ncrate-type = ['cdylib', 'rlib']\n";
        let manifest: CargoManifest = toml::from_str(text).unwrap();
        assert!(manifest.is_cdylib());
        assert_eq!(manifest.lib_name().as_deref(), Some("custom_game"));
    }
}
