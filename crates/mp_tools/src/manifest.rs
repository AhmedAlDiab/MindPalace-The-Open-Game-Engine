//! Shared strict `mindpalace.toml` schema for both host entry points.
use serde::Deserialize;

use crate::launch_defaults::{SimSection, WindowSection};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Manifest.
pub struct Manifest {
    /// Project.
    pub project: ProjectSection,
    /// Game.
    pub game: GameSection,
    /// Features.
    pub features: FeaturesSection,
    /// Scripting.
    pub scripting: ScriptingSection,
    /// Android.
    pub android: AndroidSection,
    /// Ads.
    pub ads: AdsSection,
    /// Window.
    pub window: Option<WindowSection>,
    /// Sim.
    pub sim: Option<SimSection>,
    /// Web.
    pub web: WebSection,
    /// Optional project validation contracts.
    pub validation: ValidationSection,
    /// Optional UI target and touch-size contract section.
    pub ui: UiSection,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
/// Optional `[ui]` target and touch-target contract section in `mindpalace.toml`.
pub struct UiSection {
    /// Target platform family (`mobile` or `desktop`).
    pub target: Option<String>,
    /// Minimum interactive touch target size in dp.
    pub min_touch_dp: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Optional `[validation]` contract section in `mindpalace.toml`.
pub struct ValidationSection {
    /// Entity names required to exist in the validated scene.
    pub required_entities: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Web build configuration section.
pub struct WebSection {
    /// Glob, suffix, or prefix patterns excluded from generated web bundles.
    pub exclude_assets: Vec<String>,
    /// Glob, suffix, or prefix patterns explicitly kept in generated web bundles.
    pub include_assets: Vec<String>,
    /// Compress `.rgba` assets into `.rgba.gz` during multi-file web staging.
    #[serde(default)]
    pub compress_assets: bool,
    /// Optional per-frame fixed-tick cap emitted to `mp_web.json`.
    #[serde(default)]
    pub max_ticks_per_frame: Option<u32>,
    /// Whether the web host may catch up dropped fixed ticks on slow frames.
    #[serde(default)]
    pub catch_up: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Ads section.
pub struct AdsSection {
    /// Levelplay.
    pub levelplay: LevelPlaySection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Level play section.
pub struct LevelPlaySection {
    /// Adapters.
    pub adapters: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Project section.
pub struct ProjectSection {
    /// Name.
    pub name: Option<String>,
    /// Main scene.
    pub main_scene: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Game section.
pub struct GameSection {
    /// Identifier.
    pub id: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Version.
    pub version: String,
    /// Orientation.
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
/// Features section.
pub struct FeaturesSection {
    /// Whether ads is enabled.
    pub ads: bool,
    /// Ad provider.
    pub ad_provider: Option<String>,
    /// Whether billing is enabled.
    pub billing: bool,
    /// Whether play games is enabled.
    pub play_games: bool,
    /// Whether audio is enabled.
    pub audio: bool,
    /// Whether complex text is enabled.
    pub complex_text: bool,
    /// Whether scripting is enabled.
    pub scripting: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Scripting section.
pub struct ScriptingSection {
    /// Entry.
    pub entry: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Android section.
pub struct AndroidSection {
    /// Locales.
    pub locales: Vec<String>,
    /// Minimum SDK.
    pub min_sdk: u32,
    /// Target SDK.
    pub target_sdk: u32,
    /// Version code.
    pub version_code: u32,
    /// Version name.
    pub version_name: String,
    /// App name.
    pub app_name: Option<String>,
    /// Orientation.
    pub orientation: Option<String>,
    /// Icon foreground.
    pub icon_foreground: Option<String>,
    /// Icon background.
    pub icon_background: Option<String>,
    /// AdMob app identifier.
    pub admob_app_id: Option<String>,
    /// Levelplay app key.
    pub levelplay_app_key: Option<String>,
    /// Play games app identifier.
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
