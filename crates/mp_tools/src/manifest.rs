//! Shared strict `mindpalace.toml` schema for both host entry points.
use serde::Deserialize;

use crate::launch_defaults::{SimSection, WindowSection};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Manifest {
    pub project: ProjectSection,
    pub game: GameSection,
    pub features: FeaturesSection,
    pub scripting: ScriptingSection,
    pub android: AndroidSection,
    pub ads: AdsSection,
    pub window: Option<WindowSection>,
    pub sim: Option<SimSection>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdsSection {
    pub levelplay: LevelPlaySection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LevelPlaySection {
    pub adapters: Vec<String>,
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
    pub scripting: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScriptingSection {
    pub entry: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AndroidSection {
    pub locales: Vec<String>,
    pub min_sdk: u32,
    pub target_sdk: u32,
    pub version_code: u32,
    pub version_name: String,
    pub app_name: Option<String>,
    pub orientation: Option<String>,
    pub icon_foreground: Option<String>,
    pub icon_background: Option<String>,
    pub admob_app_id: Option<String>,
    pub levelplay_app_key: Option<String>,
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
