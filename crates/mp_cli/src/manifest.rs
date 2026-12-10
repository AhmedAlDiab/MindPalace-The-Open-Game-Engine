//! `mindpalace.toml` parsing: project layout plus the M3 `[game]`,
//! `[features]` and `[android]` tables (engine design notes §E.4).
//!
//! `mp build android` derives the Cargo feature list from `[features]` so
//! there is exactly one place where monetization is switched on.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::CliError;

pub const DEFAULT_SCENE: &str = "scenes/main.scene.json";

/// The four fixed M3 Cargo features (engine design notes §D.4).
pub const FEATURE_ADMOB: &str = "monetization-admob";
pub const FEATURE_LEVELPLAY: &str = "monetization-levelplay";
pub const FEATURE_BILLING: &str = "billing-googleplay";
pub const FEATURE_PLAY_GAMES: &str = "play-games";
pub const KNOWN_FEATURES: [&str; 4] = [
    FEATURE_ADMOB,
    FEATURE_LEVELPLAY,
    FEATURE_BILLING,
    FEATURE_PLAY_GAMES,
];

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub project: ProjectSection,
    pub game: GameSection,
    pub features: FeaturesSection,
    pub android: AndroidSection,
    pub window: Option<WindowSection>,
    pub sim: Option<SimSection>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ProjectSection {
    pub name: Option<String>,
    pub main_scene: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct GameSection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: String,
    pub orientation: String,
}

impl Default for GameSection {
    fn default() -> Self {
        Self {
            id: None,
            name: None,
            version: "0.1.0".to_owned(),
            orientation: "portrait".to_owned(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FeaturesSection {
    pub ads: bool,
    pub ad_provider: Option<String>,
    pub billing: bool,
    pub play_games: bool,
    pub audio: bool,
    pub complex_text: bool,
}

impl FeaturesSection {
    /// Map `[features]` to the fixed Cargo feature list. The two ad providers
    /// are mutually exclusive: `ad_provider` selects exactly one.
    pub fn cargo_features(&self) -> Result<Vec<&'static str>, CliError> {
        let mut out = Vec::new();
        if self.ads {
            match self.ad_provider.as_deref() {
                Some("admob") => out.push(FEATURE_ADMOB),
                Some("levelplay") => out.push(FEATURE_LEVELPLAY),
                Some(other) => {
                    return Err(CliError::validation(format!(
                        "unknown ad_provider `{other}`; expected `admob` or `levelplay`"
                    )));
                }
                None => {
                    return Err(CliError::validation(
                        "features.ads = true requires features.ad_provider (`admob` or `levelplay`)",
                    ));
                }
            }
        }
        if self.billing {
            out.push(FEATURE_BILLING);
        }
        if self.play_games {
            out.push(FEATURE_PLAY_GAMES);
        }
        Ok(out)
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct AndroidSection {
    pub min_sdk: u32,
    pub target_sdk: u32,
    pub version_code: u32,
    pub version_name: String,
    /// Launcher label override; `None` falls back to `[game]`/project name.
    pub app_name: Option<String>,
    /// Screen orientation override; `None` falls back to `[game].orientation`.
    pub orientation: Option<String>,
    /// Foreground PNG (project-relative) for the adaptive launcher icon.
    pub icon_foreground: Option<String>,
    /// `#RRGGBB` colour or project-relative background PNG.
    pub icon_background: Option<String>,
}

impl Default for AndroidSection {
    fn default() -> Self {
        Self {
            min_sdk: 27,
            target_sdk: 36,
            version_code: 1,
            version_name: "0.1.0".to_owned(),
            app_name: None,
            orientation: None,
            icon_foreground: None,
            icon_background: None,
        }
    }
}

impl AndroidSection {
    /// Validate store-metadata fields (orientation enum, version floor,
    /// icon-background shape). File existence is checked at build time.
    pub fn validate(&self) -> Result<(), CliError> {
        if self.version_code == 0 {
            return Err(CliError::validation("android.version_code must be >= 1"));
        }
        if let Some(orientation) = self.orientation.as_deref()
            && !matches!(orientation, "portrait" | "landscape" | "sensor")
        {
            return Err(CliError::validation(format!(
                "android.orientation `{orientation}` is invalid; expected one of: portrait, landscape, sensor"
            )));
        }
        if let Some(background) = self.icon_background.as_deref() {
            crate::icons::parse_icon_background(background)?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct WindowSection {
    pub width: u32,
    pub height: u32,
}

impl Default for WindowSection {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 2400,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct SimSection {
    pub default_seed: u64,
}

impl Default for SimSection {
    fn default() -> Self {
        Self { default_seed: 42 }
    }
}

impl Manifest {
    /// Read `mindpalace.toml` from a project root.
    pub fn load(root: &Path) -> Result<Self, CliError> {
        let path = root.join("mindpalace.toml");
        let text = std::fs::read_to_string(&path).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", path.display()))
        })?;
        toml::from_str(&text)
            .map_err(|error| CliError::validation(format!("invalid {}: {error}", path.display())))
    }

    /// Resolve a user-supplied path (project dir or scene file) to
    /// `(project_root, manifest)`.
    pub fn find(input: &Path) -> Result<(PathBuf, Self), CliError> {
        let raw = if input.is_file() {
            input.parent().unwrap_or(Path::new(".")).to_path_buf()
        } else {
            input.to_path_buf()
        };
        // Canonicalize so downstream walks (workspace root, Gradle cwd) are
        // absolute even when the caller passed "." or a relative path.
        let root = std::fs::canonicalize(&raw).map_err(|error| {
            CliError::asset(format!("could not resolve {}: {error}", raw.display()))
        })?;
        if !root.join("mindpalace.toml").is_file() {
            return Err(CliError::asset(format!(
                "{} has no mindpalace.toml (not a MindPalace project)",
                root.display()
            )));
        }
        Ok((root.clone(), Self::load(&root)?))
    }

    /// Validate an explicit `--features` list: known names only, and the two
    /// ad providers are mutually exclusive.
    pub fn validate_feature_list(list: &str) -> Result<Vec<String>, CliError> {
        let features: Vec<String> = list
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect();
        for feature in &features {
            if !KNOWN_FEATURES.contains(&feature.as_str()) {
                return Err(CliError::validation(format!(
                    "unknown feature `{feature}`; expected one of {}",
                    KNOWN_FEATURES.join(", ")
                )));
            }
        }
        if features.iter().any(|f| f == FEATURE_ADMOB)
            && features.iter().any(|f| f == FEATURE_LEVELPLAY)
        {
            return Err(CliError::validation(format!(
                "{FEATURE_ADMOB} and {FEATURE_LEVELPLAY} are mutually exclusive; enable one ad provider"
            )));
        }
        Ok(features)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_design_notes_e4() {
        let manifest: Manifest = toml::from_str("[project]\nname = \"x\"\n").unwrap();
        assert_eq!(manifest.android.min_sdk, 27);
        assert_eq!(manifest.android.target_sdk, 36);
        assert_eq!(manifest.game.orientation, "portrait");
        assert!(!manifest.features.ads);
        assert!(!manifest.features.billing);
        assert!(!manifest.features.play_games);
        assert!(
            manifest
                .features
                .cargo_features()
                .unwrap_or_else(|_| panic!("default features must be empty"))
                .is_empty()
        );
    }

    #[test]
    fn feature_mapping_is_exclusive_and_fixed() {
        let manifest: Manifest = toml::from_str(
            "[features]\nads = true\nad_provider = \"admob\"\nbilling = true\nplay_games = true\n",
        )
        .unwrap();
        let features = manifest
            .features
            .cargo_features()
            .unwrap_or_else(|_| panic!("admob+billing+play_games must map"));
        assert_eq!(
            features,
            vec![FEATURE_ADMOB, FEATURE_BILLING, FEATURE_PLAY_GAMES]
        );

        let manifest: Manifest =
            toml::from_str("[features]\nads = true\nad_provider = \"levelplay\"\n").unwrap();
        let features = manifest
            .features
            .cargo_features()
            .unwrap_or_else(|_| panic!("levelplay must map"));
        assert_eq!(features, vec![FEATURE_LEVELPLAY]);

        let manifest: Manifest = toml::from_str("[features]\nads = true\n").unwrap();
        assert!(manifest.features.cargo_features().is_err());

        let manifest: Manifest =
            toml::from_str("[features]\nads = true\nad_provider = \"snap\"\n").unwrap();
        assert!(manifest.features.cargo_features().is_err());
    }

    #[test]
    fn feature_list_validation_rejects_unknown_and_both_ad_providers() {
        assert!(Manifest::validate_feature_list("billing-googleplay").is_ok());
        assert!(Manifest::validate_feature_list("play-games, billing-googleplay").is_ok());
        assert!(
            Manifest::validate_feature_list("monetization-admob,monetization-levelplay").is_err()
        );
        assert!(Manifest::validate_feature_list("monetization-snapads").is_err());
        let empty = Manifest::validate_feature_list("").unwrap_or_else(|_| panic!("empty list ok"));
        assert!(empty.is_empty());
    }
}
