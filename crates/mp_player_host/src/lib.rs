//! Reusable player host for JSON-only MindPalace projects.
//!
//! `mp new` with the default (`empty`) or `2d-arcade` template writes a project
//! that has no `Cargo.toml`: the game is pure data (a scene plus optional baked
//! assets). `mp build android` compiles the `mp_player` `cdylib`, which uses
//! this crate. A `--template rust` project depends on this crate directly, so
//! it gets the same host while keeping its own `cdylib`.
//!
//! `mp_host.json` lives in the project root and is also packaged in the APK:
//!
//! ```json
//! { "scene": "scenes/main.scene.json", "seed": 42 }
//! ```

pub mod back;

pub use back::{BackAction, back_action};

use std::path::Path;

use mp_platform::AssetSource;
use mp_runtime::GameApp;
use mp_schema::validate_scene;
use serde::Deserialize;

/// Host descriptor file read from the project root (and packaged in the APK).
pub const HOST_FILE: &str = "mp_host.json";
/// Scene used when `mp_host.json` is absent.
pub const DEFAULT_SCENE: &str = "scenes/main.scene.json";
/// Seed used when `mp_host.json` is absent.
pub const DEFAULT_SEED: u64 = 42;

/// Contents of `mp_host.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct HostSettings {
    /// Project-relative scene path.
    pub scene: String,
    /// Deterministic simulation seed.
    pub seed: u64,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            scene: DEFAULT_SCENE.to_owned(),
            seed: DEFAULT_SEED,
        }
    }
}

impl HostSettings {
    /// Parse `mp_host.json` text.
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|error| format!("invalid {HOST_FILE}: {error}"))
    }

    /// Read `mp_host.json` from a project root. A missing file yields defaults,
    /// so older scaffolds keep working.
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(HOST_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_json(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("could not read {}: {error}", path.display())),
        }
    }
}

/// Build the deterministic app from a packaged scene. Used by the Android host
/// and by the headless `mp_player` binary.
pub fn build_app(
    settings: &HostSettings,
    source: std::sync::Arc<dyn AssetSource>,
    scene_path: &str,
) -> Result<GameApp, String> {
    let text = source
        .read_string(Path::new(scene_path))
        .map_err(|error| format!("could not read {scene_path}: {error}"))?;
    let scene = validate_scene(scene_path, &text)
        .map_err(|report| format!("{scene_path} failed validation: {:?}", report.errors))?;
    GameApp::from_scene_with_source(scene, settings.seed, source, Path::new(scene_path))
        .map_err(|error| format!("could not build {scene_path}: {error}"))
}

#[cfg(target_os = "android")]
mod android_host;
#[cfg(target_os = "android")]
mod ui_present;

#[cfg(target_os = "android")]
pub use android_host::PlayerHost;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_scaffold() {
        let settings = HostSettings::default();
        assert_eq!(settings.scene, DEFAULT_SCENE);
        assert_eq!(settings.seed, DEFAULT_SEED);
    }

    #[test]
    fn json_round_trips_and_rejects_unknown_fields() {
        let parsed = HostSettings::from_json(r#"{"scene":"scenes/a.json","seed":7}"#).unwrap();
        assert_eq!(parsed.scene, "scenes/a.json");
        assert_eq!(parsed.seed, 7);
        assert!(HostSettings::from_json(r#"{"scene":"a.json","bogus":1}"#).is_err());
        assert!(HostSettings::from_json("{").is_err());
    }

    #[test]
    fn partial_json_uses_defaults() {
        let parsed = HostSettings::from_json(r#"{"seed":3}"#).unwrap();
        assert_eq!(parsed.scene, DEFAULT_SCENE);
        assert_eq!(parsed.seed, 3);
    }
}
