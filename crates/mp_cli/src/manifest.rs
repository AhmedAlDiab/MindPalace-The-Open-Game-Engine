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
#[serde(default, deny_unknown_fields)]
pub struct Manifest {
    pub project: ProjectSection,
    pub game: GameSection,
    pub features: FeaturesSection,
    pub android: AndroidSection,
    pub window: Option<WindowSection>,
    pub sim: Option<SimSection>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectSection {
    pub name: Option<String>,
    pub main_scene: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
#[serde(default, deny_unknown_fields)]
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
#[serde(default, deny_unknown_fields)]
pub struct AndroidSection {
    /// Resource locales to keep; an empty list keeps them all.
    pub locales: Vec<String>,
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
    /// AdMob app id (`ca-app-pub-…~…`), required by `monetization-admob`.
    pub admob_app_id: Option<String>,
    /// LevelPlay app key, required by `monetization-levelplay`.
    pub levelplay_app_key: Option<String>,
    /// Play Games app id (digits), required by `play-games`.
    pub play_games_app_id: Option<String>,
}

impl Default for AndroidSection {
    fn default() -> Self {
        Self {
            min_sdk: 27,
            locales: vec!["en".to_owned()],
            target_sdk: 36,
            version_code: 1,
            version_name: "0.1.0".to_owned(),
            app_name: None,
            orientation: None,
            icon_foreground: None,
            icon_background: None,
            admob_app_id: None,
            levelplay_app_key: None,
            play_games_app_id: None,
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
        // The native libraries are built with cargo-ndk for this API level, and
        // the shell has no fallback below API 27: a lower floor would produce an
        // APK the toolchain cannot build.
        if self.min_sdk < 27 {
            return Err(CliError::validation(format!(
                "android.min_sdk {} is below the API 27 floor (cargo-ndk builds the native \
                 libraries for this level)",
                self.min_sdk
            )));
        }
        if self.target_sdk < self.min_sdk {
            return Err(CliError::validation(format!(
                "android.target_sdk {} is below android.min_sdk {}",
                self.target_sdk, self.min_sdk
            )));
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

    /// Require the ids the enabled optional SDKs need at runtime.
    ///
    /// Gradle falls back to Google's sample ids so a standalone Android Studio
    /// build still compiles. That fallback is useless for a real build: a sample
    /// App ID shows test ads and earns nothing, and a sample Play Games id never
    /// signs in. `mp build android` therefore refuses the combination instead of
    /// shipping a build that silently does nothing.
    pub fn validate_features(&self, features: &[String]) -> Result<(), CliError> {
        let enabled = |feature: &str| features.iter().any(|name| name == feature);
        if enabled(FEATURE_ADMOB) {
            match non_empty(self.admob_app_id.as_deref()) {
                None => {
                    return Err(CliError::validation(
                        "android.admob_app_id is required when monetization-admob is enabled \
                         (AdMob app id, format ca-app-pub-<digits>~<digits>)",
                    ));
                }
                Some(id) if !is_admob_app_id(id) => {
                    return Err(CliError::validation(format!(
                        "android.admob_app_id `{id}` is not an AdMob app id; expected \
                         ca-app-pub-<digits>~<digits>"
                    )));
                }
                Some(_) => {}
            }
        }
        if enabled(FEATURE_LEVELPLAY) {
            match non_empty(self.levelplay_app_key.as_deref()) {
                None => {
                    return Err(CliError::validation(
                        "android.levelplay_app_key is required when monetization-levelplay is \
                         enabled (LevelPlay app key from the Unity LevelPlay dashboard)",
                    ));
                }
                Some(key) if key.len() < 6 || !key.chars().all(|ch| ch.is_ascii_alphanumeric()) => {
                    return Err(CliError::validation(format!(
                        "android.levelplay_app_key `{key}` is not a LevelPlay app key; expected \
                         at least 6 ASCII letters or digits"
                    )));
                }
                Some(_) => {}
            }
        }
        if enabled(FEATURE_PLAY_GAMES) {
            match non_empty(self.play_games_app_id.as_deref()) {
                None => {
                    return Err(CliError::validation(
                        "android.play_games_app_id is required when play-games is enabled \
                         (numeric Play Games Services app id)",
                    ));
                }
                Some(id)
                    if !(6..=20).contains(&id.len())
                        || !id.chars().all(|ch| ch.is_ascii_digit()) =>
                {
                    return Err(CliError::validation(format!(
                        "android.play_games_app_id `{id}` must be 6-20 digits"
                    )));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

/// `Some(trimmed)` when the field holds visible text.
fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

/// `ca-app-pub-<digits>~<digits>`.
fn is_admob_app_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("ca-app-pub-") else {
        return false;
    };
    let Some((publisher, app)) = rest.split_once('~') else {
        return false;
    };
    !publisher.is_empty()
        && !app.is_empty()
        && publisher.chars().all(|ch| ch.is_ascii_digit())
        && app.chars().all(|ch| ch.is_ascii_digit())
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
#[serde(default, deny_unknown_fields)]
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
        assert_eq!(manifest.android.locales, ["en"]);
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
    fn both_shipped_example_manifests_pass_strict_parsing() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        for name in ["m2_arcade", "m4_hybrid_3d"] {
            Manifest::load(&examples.join(name)).expect("valid example manifest");
        }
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
    fn the_min_sdk_floor_and_target_order_are_enforced() {
        let android = android_with("[project]\nname = \"x\"\n\n[android]\nmin_sdk = 26\n");
        let error = android.validate().expect_err("API 26 is below the floor");
        assert!(format!("{error:?}").contains("min_sdk"), "{error:?}");

        let android =
            android_with("[project]\nname = \"x\"\n\n[android]\nmin_sdk = 34\ntarget_sdk = 33\n");
        assert!(android.validate().is_err(), "target below min is invalid");

        // The defaults (27 / 36) pass, and a raised floor is fine.
        assert!(android_with("[project]\nname = \"x\"\n").validate().is_ok());
        assert!(
            android_with("[project]\nname = \"x\"\n\n[android]\nmin_sdk = 34\n")
                .validate()
                .is_ok()
        );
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

    fn android_with(toml_text: &str) -> AndroidSection {
        let manifest: Manifest = toml::from_str(toml_text).expect("valid manifest");
        manifest.android
    }

    #[test]
    fn an_ad_build_without_an_app_id_is_rejected() {
        let android = android_with("[project]\nname = \"x\"\n");
        let error = android
            .validate_features(&[FEATURE_ADMOB.to_owned()])
            .expect_err("monetization-admob needs android.admob_app_id");
        assert!(
            format!("{error:?}").contains("admob_app_id"),
            "the message names the TOML key: {error:?}"
        );
    }

    #[test]
    fn a_sample_admob_id_is_rejected() {
        let android = android_with(
            "[project]\nname = \"x\"\n\n[android]\nadmob_app_id = \"ca-app-pub-3940256099942544~3347511713x\"\n",
        );
        assert!(
            android
                .validate_features(&[FEATURE_ADMOB.to_owned()])
                .is_err()
        );
        let android =
            android_with("[project]\nname = \"x\"\n\n[android]\nadmob_app_id = \"pub-123~456\"\n");
        assert!(
            android
                .validate_features(&[FEATURE_ADMOB.to_owned()])
                .is_err()
        );
    }

    #[test]
    fn a_well_formed_admob_id_passes() {
        let android = android_with(
            "[project]\nname = \"x\"\n\n[android]\nadmob_app_id = \"ca-app-pub-3940256099942544~3347511713\"\n",
        );
        assert!(
            android
                .validate_features(&[FEATURE_ADMOB.to_owned()])
                .is_ok()
        );
        // The id is only required when the feature is enabled.
        assert!(android.validate_features(&[]).is_ok());
    }

    #[test]
    fn levelplay_and_play_games_need_their_own_ids() {
        let android = android_with("[project]\nname = \"x\"\n");
        assert!(
            android
                .validate_features(&[FEATURE_LEVELPLAY.to_owned()])
                .is_err()
        );
        assert!(
            android
                .validate_features(&[FEATURE_PLAY_GAMES.to_owned()])
                .is_err()
        );

        let android = android_with(
            "[project]\nname = \"x\"\n\n[android]\nlevelplay_app_key = \"85460dcd\"\nplay_games_app_id = \"123456789012\"\n",
        );
        assert!(
            android
                .validate_features(&[FEATURE_LEVELPLAY.to_owned(), FEATURE_PLAY_GAMES.to_owned()])
                .is_ok()
        );
        // A non-numeric Play Games id is not a signing-in app id.
        let android =
            android_with("[project]\nname = \"x\"\n\n[android]\nplay_games_app_id = \"abc123\"\n");
        assert!(
            android
                .validate_features(&[FEATURE_PLAY_GAMES.to_owned()])
                .is_err()
        );
    }
}
