//! Inputs checked before Gradle can create or modify build outputs.
use crate::{CliError, manifest::Manifest};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Abi {
    Arm64V8a,
    #[value(name = "x86_64")]
    X86_64,
    #[default]
    All,
}

impl Abi {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arm64V8a => "arm64-v8a",
            Self::X86_64 => "x86_64",
            Self::All => "all",
        }
    }
    pub fn validate(self, aab: bool) -> Result<(), CliError> {
        if aab && !matches!(self, Self::All) {
            return Err(CliError::validation("AAB builds require --abi all"));
        }
        Ok(())
    }
}

pub fn validate(root: &Path, manifest: &Manifest) -> Result<(), CliError> {
    use crate::manifest::AndroidValidation;
    manifest.android.validate()?;
    let path = root.join(
        mp_platform::assets::resolve_within(
            root,
            Path::new(""),
            manifest
                .project
                .main_scene
                .as_deref()
                .unwrap_or(crate::manifest::DEFAULT_SCENE),
        )
        .map_err(|e| CliError::validation(format!("project.main_scene: {e}")))?,
    );
    let directory = path.parent().unwrap_or(root);
    let mut paths = Vec::new();
    // Native games such as M4 can construct their scene entirely in Rust.
    if manifest.project.main_scene.is_some() || path.exists() || !root.join("Cargo.toml").is_file()
    {
        paths.push(path.clone());
    }
    if directory != root && directory.is_dir() {
        collect_scenes(directory, &mut paths, true)?;
    }
    let scenes = root.join(
        mp_platform::assets::resolve_within(root, Path::new(""), "scenes")
            .map_err(|e| CliError::validation(e.to_string()))?,
    );
    if scenes != directory && scenes.is_dir() {
        collect_scenes(&scenes, &mut paths, true)?;
    }
    collect_scenes(root, &mut paths, false)?;
    paths.sort();
    paths.dedup();
    for path in paths {
        validate_scene(&path)?;
    }
    Ok(())
}

fn collect_scenes(
    directory: &Path,
    paths: &mut Vec<std::path::PathBuf>,
    recursive: bool,
) -> Result<(), CliError> {
    let entries = std::fs::read_dir(directory)
        .map_err(|e| CliError::asset(format!("could not scan {}: {e}", directory.display())))?;
    for entry in entries {
        let entry = entry.map_err(|e| CliError::asset(e.to_string()))?;
        let kind = entry
            .file_type()
            .map_err(|e| CliError::asset(e.to_string()))?;
        let path = entry.path();
        if kind.is_dir() && recursive {
            if !matches!(
                entry.file_name().to_str(),
                Some("target" | "android" | ".git" | "build" | ".gradle" | "node_modules")
            ) {
                collect_scenes(&path, paths, true)?;
            }
        } else if kind.is_file() && entry.file_name().to_string_lossy().ends_with(".scene.json") {
            paths.push(path);
        }
    }
    Ok(())
}

fn validate_scene(path: &Path) -> Result<(), CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", path.display())))?;
    let scene =
        mp_schema::validate_scene(&path.display().to_string(), &text).map_err(|report| {
            CliError::validation(format!(
                "scene validation failed in {}: {:?}",
                path.display(),
                report.errors
            ))
        })?;
    let report = mp_tools::validate_scene_assets(&scene, path);
    if !report.errors.is_empty() {
        return Err(CliError::asset(format!(
            "asset validation failed: {:?}",
            report.errors
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_scene_is_optional_only_when_implicit() {
        let root = std::env::temp_dir().join(format!("mp-native-scene-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut manifest = Manifest::default();
        assert!(validate(&root, &manifest).is_err());
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        validate(&root, &manifest).unwrap();
        for path in ["missing.json", "../outside.json", "C:scene.json"] {
            manifest.project.main_scene = Some(path.into());
            assert!(validate(&root, &manifest).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validation_scans_root_files_manifest_scene_directory_and_scenes() {
        let root = std::env::temp_dir().join(format!("mp-build-scope-{}", std::process::id()));
        let valid = r#"{"version":1,"name":"scope","canvas":{"width":360,"height":640},"root_entities":[]}"#;
        for directory in [
            "levels",
            "scenes",
            "unrelated",
            "levels/target",
            "levels/android",
            "levels/.git",
            "levels/build",
            "levels/.gradle",
            "levels/node_modules",
        ] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
            std::fs::write(root.join(directory).join("ignored.scene.json"), "invalid").unwrap();
        }
        std::fs::write(root.join("levels/ignored.scene.json"), valid).unwrap();
        std::fs::write(root.join("scenes/ignored.scene.json"), valid).unwrap();
        std::fs::write(root.join("levels/main.json"), valid).unwrap();
        let mut manifest = Manifest::default();
        manifest.project.main_scene = Some("levels/main.json".into());
        validate(&root, &manifest).unwrap();
        let root_scene = root.join("root.scene.json");
        std::fs::write(&root_scene, "invalid").unwrap();
        assert!(validate(&root, &manifest).is_err());
        std::fs::write(&root_scene, valid).unwrap();
        validate(&root, &manifest).unwrap();
        for directory in ["levels", "scenes"] {
            let path = root.join(directory).join("ignored.scene.json");
            std::fs::write(&path, "invalid").unwrap();
            assert!(validate(&root, &manifest).is_err());
            std::fs::write(path, valid).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn aab_requires_all_but_release_apks_accept_single_abi() {
        assert!(Abi::Arm64V8a.validate(true).is_err());
        assert!(Abi::X86_64.validate(true).is_err());
        assert!(Abi::All.validate(true).is_ok());
        assert!(Abi::Arm64V8a.validate(false).is_ok());
        assert!(Abi::X86_64.validate(false).is_ok());
    }
}
