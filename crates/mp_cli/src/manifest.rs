//! `mindpalace.toml` parsing: project layout plus the M3 `[game]`,
//! `[features]` and `[android]` tables (engine design notes §E.4).
//!
//! `mp build android` derives the Cargo feature list from `[features]` so
//! there is exactly one place where monetization is switched on.

use std::path::{Path, PathBuf};

pub use mp_tools::manifest::{
    AndroidSection, FeaturesSection, GameSection, ProjectSection, ScriptingSection, UiSection,
    ValidationSection, WebSection,
};
use serde::Deserialize;

use crate::CliError;

pub const DEFAULT_SCENE: &str = "scenes/main.scene.json";

/// The four fixed M3 Cargo features (engine design notes §D.4).
pub const FEATURE_ADMOB: &str = "monetization-admob";
pub const FEATURE_LEVELPLAY: &str = "monetization-levelplay";
pub const FEATURE_BILLING: &str = "billing-googleplay";
pub const FEATURE_PLAY_GAMES: &str = "play-games";
pub const FEATURE_SCRIPTING: &str = "scripting";
pub const KNOWN_FEATURES: [&str; 5] = [
    FEATURE_ADMOB,
    FEATURE_LEVELPLAY,
    FEATURE_BILLING,
    FEATURE_PLAY_GAMES,
    FEATURE_SCRIPTING,
];

#[derive(Debug, Default, Deserialize)]
#[serde(from = "mp_tools::manifest::Manifest")]
pub struct Manifest {
    pub project: ProjectSection,
    pub game: GameSection,
    pub features: FeaturesSection,
    pub scripting: ScriptingSection,
    pub android: AndroidSection,
    pub ads: mp_tools::manifest::AdsSection,
    #[cfg_attr(not(feature = "preview"), allow(dead_code))]
    pub window: Option<WindowSection>,
    pub sim: Option<SimSection>,
    pub web: WebSection,
    pub validation: ValidationSection,
    /// UI.
    pub ui: UiSection,
}

impl From<mp_tools::manifest::Manifest> for Manifest {
    fn from(value: mp_tools::manifest::Manifest) -> Self {
        Self {
            project: value.project,
            game: value.game,
            features: value.features,
            scripting: value.scripting,
            android: value.android,
            ads: value.ads,
            window: value.window,
            sim: value.sim,
            web: value.web,
            validation: value.validation,
            ui: value.ui,
        }
    }
}

pub trait FeatureMapping {
    fn cargo_features(&self) -> Result<Vec<&'static str>, CliError>;
}

impl FeatureMapping for FeaturesSection {
    /// Map `[features]` to the fixed Cargo feature list. The two ad providers
    /// are mutually exclusive: `ad_provider` selects exactly one.
    fn cargo_features(&self) -> Result<Vec<&'static str>, CliError> {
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
        if self.scripting {
            out.push(FEATURE_SCRIPTING);
        }
        Ok(out)
    }
}

pub trait AndroidValidation {
    fn validate(&self) -> Result<(), CliError>;
    fn validate_features(&self, features: &[String]) -> Result<(), CliError>;
}

impl AndroidValidation for AndroidSection {
    /// Validate store-metadata fields (orientation enum, version floor,
    /// icon-background shape). File existence is checked at build time.
    fn validate(&self) -> Result<(), CliError> {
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
    fn validate_features(&self, features: &[String]) -> Result<(), CliError> {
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
                Some(id) if id == SAMPLE_ADMOB_APP_ID => {
                    return Err(CliError::validation(format!(
                        "android.admob_app_id `{id}` is Google's sample AdMob app ID; \
                         replace it with your own AdMob app ID before building"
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

/// Google's sample AdMob app ID used by standalone Android Studio fallbacks;
/// rejected by `mp build android` so test ads never ship in real builds.
const SAMPLE_ADMOB_APP_ID: &str = "ca-app-pub-3940256099942544~3347511713";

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

pub use mp_tools::launch_defaults::{SimSection, WindowSection};

// The CLI dispatches one command on the calling thread. A report can cover
// several lookups (e.g. --shots); a later hit must not hide an earlier miss.
thread_local! {
    static DEFAULTS_USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn defaults_used() -> bool {
    DEFAULTS_USED.get()
}

/// Start a new dispatch even if the preceding command emitted no report.
pub(super) fn begin_command() {
    DEFAULTS_USED.set(false);
}

impl Manifest {
    /// The nearest project boundary owns launch defaults; never inherit an
    /// outer project's settings through a nearer Cargo-only boundary.
    pub fn for_input(input: &Path) -> Result<Self, CliError> {
        match mp_platform::assets::find_project_root(input) {
            Some(root) if root.join("mindpalace.toml").is_file() => Self::load(&root),
            _ => {
                DEFAULTS_USED.set(true);
                Ok(Self::default())
            }
        }
    }
    /// Read `mindpalace.toml` from a project root.
    pub fn load(root: &Path) -> Result<Self, CliError> {
        let path = root.join("mindpalace.toml");
        let text = std::fs::read_to_string(&path).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", path.display()))
        })?;
        let manifest: Self = toml::from_str(&text).map_err(|error| {
            CliError::validation(format!("invalid {}: {error}", path.display()))
        })?;
        if let Some(id) = manifest.game.id.as_deref() {
            validate_game_id(id)?;
        }
        if let Some(entry) = manifest.scripting.entry.as_deref() {
            mp_platform::assets::resolve_within(root, root, entry).map_err(|error| {
                CliError::validation(format!("invalid scripting.entry `{entry}`: {error}"))
            })?;
        }
        for adapter in &manifest.ads.levelplay.adapters {
            if adapter != "unityads" {
                return Err(CliError::validation(format!(
                    "unknown LevelPlay adapter `{adapter}`; expected unityads"
                )));
            }
        }
        if let Ok(value) = toml::from_str::<toml::Value>(&text) {
            for key in ["audio", "complex_text"] {
                if value.get("features").and_then(|v| v.get(key)).is_some() {
                    eprintln!(
                        "warning: [features] {key} is deprecated and ignored; the runtime provides it automatically"
                    );
                }
            }
        }
        Ok(manifest)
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

    /// Reject `features.scripting = true` on compiled templates whose `Cargo.toml`
    /// does not declare a `scripting` feature.
    pub fn validate_scripting_cargo_feature(&self, root: &Path) -> Result<(), CliError> {
        if !self.features.scripting {
            return Ok(());
        }
        let cargo_path = root.join("Cargo.toml");
        if cargo_path.is_file() {
            let cargo = crate::cargo_manifest::CargoManifest::read(&cargo_path)?;
            if !cargo.has_feature(FEATURE_SCRIPTING) {
                return Err(CliError::validation(
                    "features.scripting = true is not supported by this project template because \
                     Cargo.toml does not declare a `scripting` feature; scaffold with \
                     `mp new --template luau` or declare `scripting = [\"mp_player_host/scripting\"]` \
                     in Cargo.toml",
                ));
            }
        }
        Ok(())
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

pub(crate) fn validate_game_id(id: &str) -> Result<(), CliError> {
    if is_java_package_id(id) {
        return Ok(());
    }
    Err(CliError::validation(format!(
        "invalid game.id `{id}`; expected a dot-separated Java package with at least two ASCII identifier segments"
    )))
}

fn is_java_package_id(id: &str) -> bool {
    let mut segments = id.split('.');
    const JAVA_KEYWORDS: &[&str] = &[
        "abstract",
        "assert",
        "boolean",
        "break",
        "byte",
        "case",
        "catch",
        "char",
        "class",
        "const",
        "continue",
        "default",
        "do",
        "double",
        "else",
        "enum",
        "extends",
        "final",
        "finally",
        "float",
        "for",
        "goto",
        "if",
        "implements",
        "import",
        "instanceof",
        "int",
        "interface",
        "long",
        "native",
        "new",
        "package",
        "private",
        "protected",
        "public",
        "return",
        "short",
        "static",
        "strictfp",
        "super",
        "switch",
        "synchronized",
        "this",
        "throw",
        "throws",
        "transient",
        "try",
        "void",
        "volatile",
        "while",
        "true",
        "false",
        "null",
        "_",
    ];
    let valid_segment = |segment: &str| {
        let mut chars = segment.chars();
        chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            && !JAVA_KEYWORDS.contains(&segment)
    };
    let Some(first) = segments.next() else {
        return false;
    };
    valid_segment(first) && segments.count() >= 1 && id.split('.').all(valid_segment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_fallback_is_scoped_to_one_command() {
        DEFAULTS_USED.set(true);
        assert!(defaults_used());
        begin_command();
        assert!(!defaults_used());
    }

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
    fn game_id_requires_valid_ascii_java_package_segments() {
        for id in ["com.example.game", "org._studio.game2"] {
            assert!(is_java_package_id(id), "{id}");
        }
        for id in [
            "game",
            "com..game",
            "9com.example",
            "com.example-game",
            "com.example.é",
            "com.example.\"bad",
            "com.class.game",
            "com._.game",
        ] {
            assert!(!is_java_package_id(id), "{id}");
        }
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
        let android = android_with(&format!(
            "[project]\nname = \"x\"\n\n[android]\nadmob_app_id = \"{SAMPLE_ADMOB_APP_ID}\"\n"
        ));
        let err = android
            .validate_features(&[FEATURE_ADMOB.to_owned()])
            .expect_err("Google's sample AdMob app ID must be rejected");
        assert!(err.message.contains("sample"), "{err:?}");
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
            "[project]\nname = \"x\"\n\n[android]\nadmob_app_id = \"ca-app-pub-1234567890123456~1234567890\"\n",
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
    fn scripting_feature_requires_cargo_declaration_on_compiled_projects() {
        let base = std::env::temp_dir().join(format!("mp-scripting-feat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let rust_dir = base.join("rust_proj");
        crate::project::scaffold(&rust_dir, "rust-demo").unwrap();
        crate::scaffold::write_rust_project_with_mode(
            &rust_dir,
            "rust-demo",
            crate::scaffold::EngineDepMode::CratesIo("0.21.0"),
        )
        .unwrap();
        let manifest_path = rust_dir.join("mindpalace.toml");
        let text = std::fs::read_to_string(&manifest_path).unwrap();
        let updated = if text.contains("[features]") {
            text.replace("[features]", "[features]\nscripting = true")
        } else {
            format!("{text}\n[features]\nscripting = true\n")
        };
        std::fs::write(&manifest_path, updated).unwrap();
        let manifest = Manifest::load(&rust_dir).unwrap();
        let err = manifest
            .validate_scripting_cargo_feature(&rust_dir)
            .expect_err("rust template lacks scripting Cargo feature");
        assert!(err.message.contains("--template luau"), "{err:?}");

        let luau_dir = base.join("luau_proj");
        crate::project::scaffold(&luau_dir, "luau-demo").unwrap();
        crate::scaffold_luau::write_luau_project_with_mode(
            &luau_dir,
            "luau-demo",
            crate::scaffold::EngineDepMode::CratesIo("0.21.0"),
        )
        .unwrap();
        let luau_manifest = Manifest::load(&luau_dir).unwrap();
        assert!(
            luau_manifest
                .validate_scripting_cargo_feature(&luau_dir)
                .is_ok()
        );
        let _ = std::fs::remove_dir_all(&base);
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

    #[test]
    fn web_section_is_optional_and_rejects_unknown_fields() {
        let default_manifest: Manifest = toml::from_str("[project]\nname = \"x\"\n").unwrap();
        assert!(default_manifest.web.exclude_assets.is_empty());
        assert!(default_manifest.web.include_assets.is_empty());

        let configured: Manifest = toml::from_str(
            "[project]\nname = \"x\"\n\n[web]\nexclude_assets = [\"*.raw\"]\ninclude_assets = [\"assets/keep.ttf\"]\n",
        )
        .unwrap();
        assert_eq!(configured.web.exclude_assets, vec!["*.raw"]);
        assert_eq!(configured.web.include_assets, vec!["assets/keep.ttf"]);

        let bad = toml::from_str::<Manifest>("[project]\nname = \"x\"\n\n[web]\nbogus = true\n");
        assert!(bad.is_err(), "unknown [web] field must be rejected");
    }
}
