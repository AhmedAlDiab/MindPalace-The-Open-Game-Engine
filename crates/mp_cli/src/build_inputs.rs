//! Inputs checked before Gradle can create or modify build outputs.
use crate::{CliError, manifest::Manifest};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum)]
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
    pub fn validate(self, release: bool) -> Result<(), CliError> {
        if release && !matches!(self, Self::All) {
            return Err(CliError::validation("release/AAB builds require --abi all"));
        }
        Ok(())
    }
}

pub fn validate(root: &Path, manifest: &Manifest) -> Result<(), CliError> {
    use crate::manifest::AndroidValidation;
    manifest.android.validate()?;
    let path = root.join(
        manifest
            .project
            .main_scene
            .as_deref()
            .unwrap_or(crate::manifest::DEFAULT_SCENE),
    );
    let mut paths = vec![path];
    collect_scenes(root, &mut paths)?;
    paths.sort();
    paths.dedup();
    for path in paths {
        validate_scene(&path)?;
    }
    Ok(())
}

fn collect_scenes(directory: &Path, paths: &mut Vec<std::path::PathBuf>) -> Result<(), CliError> {
    let entries = std::fs::read_dir(directory)
        .map_err(|e| CliError::asset(format!("could not scan {}: {e}", directory.display())))?;
    for entry in entries {
        let entry = entry.map_err(|e| CliError::asset(e.to_string()))?;
        let kind = entry
            .file_type()
            .map_err(|e| CliError::asset(e.to_string()))?;
        let path = entry.path();
        if kind.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some("target" | "android" | ".git")
            ) {
                collect_scenes(&path, paths)?;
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
