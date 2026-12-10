//! Engine-root resolution for standalone installs.
//!
//! Precedence (highest first):
//! 1. `--engine-path <dir>` CLI flag
//! 2. `MINDPALACE_HOME` environment variable
//! 3. Checkout this binary was compiled in (`CARGO_MANIFEST_DIR`,
//!    marker-validated so a stale baked path falls through instead of
//!    silently pointing at a deleted/wrong tree)
//! 4. Recorded checkout at `%LOCALAPPDATA%\MindPalace\engine-root.txt`
//!    (written by `mp doctor --record-engine-path <dir>`)
//!
//! A directory counts as an engine root when it contains
//! `crates/mp_player/Cargo.toml`.

use std::path::{Path, PathBuf};

/// Where a resolved engine root came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineSource {
    Flag,
    Env,
    Compiled,
    Recorded,
}

impl EngineSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Compiled => "compiled",
            Self::Recorded => "recorded",
        }
    }
}

/// A validated engine root plus its provenance.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineRoot {
    pub path: PathBuf,
    pub source: EngineSource,
}

fn is_engine_root(path: &Path) -> bool {
    path.join("crates/mp_player/Cargo.toml").is_file()
}

/// `%LOCALAPPDATA%\MindPalace\engine-root.txt` (created by doctor).
pub fn recorded_root_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("MindPalace")
            .join("engine-root.txt")
    })
}

fn read_recorded() -> Option<PathBuf> {
    let path = recorded_root_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let candidate = PathBuf::from(text.trim());
    is_engine_root(&candidate).then_some(candidate)
}

/// Resolve the engine root. `flag` is the `--engine-path` value, if given.
pub fn resolve_engine_root(flag: Option<&Path>) -> Result<EngineRoot, String> {
    if let Some(dir) = flag {
        if is_engine_root(dir) {
            return Ok(EngineRoot {
                path: dir.to_path_buf(),
                source: EngineSource::Flag,
            });
        }
        return Err(format!(
            "--engine-path {0} is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)",
            dir.display()
        ));
    }
    if let Ok(env_root) = std::env::var("MINDPALACE_HOME") {
        let dir = PathBuf::from(&env_root);
        if is_engine_root(&dir) {
            return Ok(EngineRoot {
                path: dir,
                source: EngineSource::Env,
            });
        }
        return Err(format!(
            "MINDPALACE_HOME={env_root} is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)"
        ));
    }
    let compiled = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .filter(|root| is_engine_root(root));
    if let Some(path) = compiled {
        return Ok(EngineRoot {
            path,
            source: EngineSource::Compiled,
        });
    }
    if let Some(path) = read_recorded() {
        return Ok(EngineRoot {
            path,
            source: EngineSource::Recorded,
        });
    }
    Err(
        "could not locate the MindPalace engine checkout: pass --engine-path <dir>, \
         set MINDPALACE_HOME, or run `mp doctor --record-engine-path <dir>` once"
            .to_owned(),
    )
}

/// Validate `dir` and record it as the fallback engine root.
/// Returns the recorded file path.
pub fn record_engine_root(dir: &Path) -> Result<PathBuf, String> {
    if !is_engine_root(dir) {
        return Err(format!(
            "{0} is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)",
            dir.display()
        ));
    }
    let file = recorded_root_path()
        .ok_or_else(|| "LOCALAPPDATA is not set; cannot record engine root".to_owned())?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    std::fs::write(&file, format!("{}\n", dir.display()))
        .map_err(|error| format!("could not write {}: {error}", file.display()))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_validation_requires_mp_player_manifest() {
        let dir = std::env::temp_dir().join(format!("mp-engine-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!is_engine_root(&dir));
        std::fs::create_dir_all(dir.join("crates/mp_player")).unwrap();
        std::fs::write(dir.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        assert!(is_engine_root(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flag_beats_everything_and_validates() {
        let dir = std::env::temp_dir().join(format!("mp-engine-flag-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/mp_player")).unwrap();
        std::fs::write(dir.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        let root = resolve_engine_root(Some(&dir)).unwrap();
        assert_eq!(root.source, EngineSource::Flag);
        assert_eq!(root.path, dir);
        let bad = resolve_engine_root(Some(Path::new("Z:/no/such/place")));
        assert!(bad.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
