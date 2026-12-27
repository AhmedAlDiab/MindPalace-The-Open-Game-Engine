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
//!
//! Primary types: [`HostSettings`], [`build_app`], [`BackAction`],
//! [`ViewportMode`], and on Android `PlayerHost`.
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod audio;
pub mod back;
#[cfg(any(target_os = "android", test))]
mod insets;
#[cfg(target_os = "android")]
mod screenshot;
pub mod services;

pub use back::{BackAction, back_action};
pub use mp_runtime::viewport::{
    ViewportMode, canvas_rect_to_physical, canvas_to_physical_scale, physical_to_canvas_scale,
};

/// Emit the Android `GameActivity` entry points (`android_main` and
/// `android_on_create`) for a game crate implementing [`mp_runtime::GamePlugin`].
#[macro_export]
macro_rules! android_entry {
    ($plugin:expr) => {
        #[cfg(target_os = "android")]
        // SAFETY: GameActivity looks up the unmangled `android_main` symbol.
        #[unsafe(no_mangle)]
        fn android_main(app: mp_android::AndroidApp) {
            mp_android::init_logging();
            let game = $crate::PlayerHost::new_with_plugin(&app, std::sync::Arc::new($plugin));
            mp_android::run(app, game);
        }

        #[cfg(target_os = "android")]
        // SAFETY: `android_on_create` is resolved with `dlsym` from the cdylib.
        #[unsafe(no_mangle)]
        pub fn android_on_create(state: &mp_android::OnCreateState) {
            mp_android::init_logging();
            mp_android::on_create(state);
        }
    };
}

use std::path::Path;

use mp_platform::AssetSource;
use mp_runtime::{GameApp, GamePlugin};
use mp_schema::{
    Canvas, Components, EntityDef, Scene, ShapeKind, ShapeSdf, Transform, validate_scene,
};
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
    /// When `true`, pressing Back without an open modal finishes the activity.
    pub quit_on_back: bool,
    /// Optional project-relative Luau entry script (used when `scripting` feature is enabled).
    pub script: Option<String>,
    /// Unified viewport coordinate mode (`letterbox` default or `edge_to_edge`).
    pub viewport_mode: ViewportMode,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            scene: DEFAULT_SCENE.to_owned(),
            seed: DEFAULT_SEED,
            quit_on_back: false,
            script: None,
            viewport_mode: ViewportMode::default(),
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
    #[cfg(feature = "scripting")]
    if let Some(script_rel) = settings.script.as_deref() {
        let script_src = source
            .read_string(Path::new(script_rel))
            .map_err(|error| format!("could not read script {script_rel}: {error}"))?;
        let plugin = mp_script::ScriptPlugin::from_source(
            script_rel,
            script_src,
            mp_script::ScriptConfig::default(),
        );
        return build_app_with_plugin(settings, source, scene_path, &plugin);
    }
    struct DataOnly;
    impl GamePlugin for DataOnly {
        fn register(&self, _: &mut GameApp) {}
    }
    build_app_with_plugin(settings, source, scene_path, &DataOnly)
}

/// Build app with plugin.
pub fn build_app_with_plugin(
    settings: &HostSettings,
    source: std::sync::Arc<dyn AssetSource>,
    scene_path: &str,
    plugin: &dyn GamePlugin,
) -> Result<GameApp, String> {
    let text = source
        .read_string(Path::new(scene_path))
        .map_err(|error| format!("could not read {scene_path}: {error}"))?;
    let scene = validate_scene(scene_path, &text)
        .map_err(|report| format!("{scene_path} failed validation: {:?}", report.errors))?;
    GameApp::from_scene_with_source_and_plugin(
        scene,
        settings.seed,
        source,
        Path::new(scene_path),
        plugin,
    )
    .map_err(|error| format!("could not build {scene_path}: {error}"))
}

/// No-op plugin installed when the packaged scene fails to load and the host
/// drops back to [`fallback_scene`].
pub struct DataOnlyPlugin;

impl GamePlugin for DataOnlyPlugin {
    fn register(&self, _: &mut GameApp) {}
}

/// Build the app from `settings.scene`, or fall back to [`fallback_scene`]
/// without the custom plugin when the packaged project cannot be loaded.
///
/// Returns `(app, used_fallback)`. When `used_fallback` is `true`, callers
/// must drop the custom plugin so it never runs against the fallback scene.
pub fn load_app_or_fallback(
    settings: &HostSettings,
    source: std::sync::Arc<dyn AssetSource>,
    plugin: &dyn GamePlugin,
) -> (GameApp, bool) {
    match build_app_with_plugin(settings, source.clone(), &settings.scene, plugin) {
        Ok(app) => (app, false),
        Err(error) => {
            #[cfg(target_os = "android")]
            log::error!(
                "packaged project failed to load: {error}; drawing the built-in fallback scene"
            );
            let _ = error;
            let app = GameApp::from_scene_with_source_and_plugin(
                fallback_scene(),
                settings.seed,
                source,
                DEFAULT_SCENE,
                &DataOnlyPlugin,
            )
            .expect("the built-in fallback scene has no asset references and must build");
            (app, true)
        }
    }
}

/// Bounded transition logger: logs the first failure of a streak only.
#[cfg(any(target_os = "android", test))]
#[derive(Debug, Default)]
pub(crate) struct FailureLog {
    logged: bool,
}

#[cfg(any(target_os = "android", test))]
impl FailureLog {
    pub(crate) fn should_log(&mut self) -> bool {
        if self.logged {
            false
        } else {
            self.logged = true;
            true
        }
    }

    pub(crate) fn reset(&mut self) {
        self.logged = false;
    }
}

/// Last-resort scene drawn when the packaged project cannot be loaded.
///
/// One dark-red square on the default canvas: no atlas, font or audio
/// references, so nothing in it can fail to resolve. A shipped player must
/// never abort because the APK carries a bad scene (`panic = "abort"` turns any
/// panic into a silent process death), so the Android host paints this instead.
pub fn fallback_scene() -> Scene {
    Scene {
        version: mp_schema::SCENE_VERSION,
        name: "fallback".to_owned(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.08, 0.02, 0.03, 1.0],
        },
        root_entities: vec![EntityDef {
            id: None,
            name: Some("fallback".to_owned()),
            components: Components {
                transform: Some(Transform {
                    x: 160.0,
                    y: 120.0,
                    ..Transform::default()
                }),
                shape_sdf: Some(ShapeSdf {
                    z_layer: 0.0,
                    shape: ShapeKind::RoundedRect,
                    size: [120.0, 120.0],
                    corner_radius: 0.0,
                    fill: [0.55, 0.08, 0.12, 1.0],
                    border: [0.55, 0.08, 0.12, 1.0],
                    border_width: 0.0,
                    shadow_feather: 0.0,
                    shadow_offset: [0.0, 0.0],
                    shadow_strength: 0.0,
                    clip_rect: None,
                }),
                ..Components::default()
            },
        }],
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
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

    #[test]
    fn fallback_scene_is_valid_and_builds_without_assets() {
        let scene = fallback_scene();
        let report = validate_scene("fallback", &serde_json::to_string(&scene).unwrap());
        assert!(
            report.is_ok(),
            "the built-in fallback must always validate: {report:?}"
        );
        let app = GameApp::from_scene(scene, DEFAULT_SEED).expect("fallback scene builds");
        assert_eq!(app.world().len(), 1);
    }

    #[test]
    fn host_settings_deserializes_quit_on_back_default_false_and_true() {
        assert!(!HostSettings::default().quit_on_back);
        assert!(!HostSettings::from_json(r#"{}"#).unwrap().quit_on_back);
        assert!(
            HostSettings::from_json(r#"{"quit_on_back":true}"#)
                .unwrap()
                .quit_on_back
        );
    }

    #[test]
    fn renderer_failure_log_is_bounded_until_reset() {
        let mut log = FailureLog::default();
        assert!(log.should_log());
        assert!(!log.should_log());
        assert!(!log.should_log());
        log.reset();
        assert!(log.should_log());
    }
}
