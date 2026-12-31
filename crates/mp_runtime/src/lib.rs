//! Deterministic ECS runtime, baked asset metadata, and quad emission.
//!
//! [`GameApp`] owns no GPU device and performs no filesystem access unless a
//! caller explicitly supplies an [`AssetSource`]. CPU atlas/font metadata is
//! kept separate from `mp_render_2d` GPU textures, allowing `mp sim` to run a
//! fully textured scene headlessly. Fixed systems execute in registration order
//! within [`FixedStage`]. Callers reuse vectors through [`GameApp::quads_into`]
//! and [`GameApp::reserve_quad_capacity`] to keep the fixed-tick/render hot path
//! allocation-free.
//!
//! Primary types: [`GameApp`], [`GamePlugin`], [`FixedStage`], [`Snapshot`],
//! [`save::VersionedSave`], and [`ui::UiTree`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod gamepad;
pub mod keyboard;
pub mod overlay;
pub mod pointer_look;
pub mod pointer_owner;
pub use pointer_look::PointerLookState;
pub use pointer_owner::{MAX_POINTER_SLOTS, PointerOwnership};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_audio::{AudioHandle, ClipBank};
use mp_core::{Color, DeterministicRng, StableId};
use mp_ecs::{Entity, MpWorld};
use mp_platform::{AssetSource, SafeAreaInsets};
#[cfg(test)]
use mp_render_2d::QUAD_FLAG_SDF;
use mp_render_2d::{
    CameraView, QuadBatch, QuadInstance, emit_tilemap_quads, frame_uv, layout_text_into,
    nine_slice_insets,
};
use mp_schema::assets::{AtlasFrame, AtlasMeta, MsdfFontMeta};
use mp_schema::{
    Camera2D, EntityDef, NineSlice, SNAPSHOT_SCHEMA_URL, Scene, ScreenSpace, ShapeKind, ShapeSdf,
    SpriteRenderer, TextMsdf, Tilemap, Transform, WidgetDef,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod audio_trace;
pub mod calendar;
pub mod canvas_space;
mod entity_ops;
pub use entity_ops::EntityGroup;
pub mod entity_pool;
pub mod feel;
pub mod gestures;
pub mod hierarchy;
pub mod host_requests;
mod hybrid_3d;
pub mod physics_bridge;
pub mod replay;
pub use replay::MAX_SIM_TICKS;
mod runtime_assets;
pub use host_requests::{
    AdRequest, AdState, BillingRequest, GamesRequest, HapticRequest, ScreenshotAction,
    ScreenshotCapture, ScreenshotReply, ScreenshotRequest, StorageRequest,
};
pub mod time_control;
mod touch_buffer;
pub use entity_pool::EntityPool;
pub use gestures::{
    GestureConfig, GestureEvent, GestureKind, GestureRecognizer, SwipeDir4, SwipeDir8,
};
pub use mp_core::MAX_EXACT_SCRIPT_ID;
pub use mp_schema::assign_ids;
pub use stroke::{StrokeConfig, StrokeEvent, SweepShape, SweepTarget};
pub use time_control::TimeControl;
pub mod camera;
pub use camera::{CameraBounds, CameraFollow, CameraRig, CameraShakeConfig, MAX_REASONABLE_ZOOM};
pub mod action_map;
pub use action_map::{
    ActionMap, InputBinding, MAX_ACTION_NAME_BYTES, MAX_ACTIONS, MAX_BINDINGS_PER_ACTION,
};
pub mod anim_sm;
mod animation_app;
mod canonical_json;
pub mod collision;
pub mod flipbook;
mod font_access;
pub mod fx;
pub mod game_phase;
pub use game_phase::{GamePhase, GamePhaseState};
pub mod gameplay_helpers;
pub use gameplay_helpers::{CooldownTimer, PathFollower};
pub mod grid;
mod hit_test;
pub mod json_budget;
pub mod levels;
pub mod locale;
mod serialized_resources;
pub use levels::{LevelFailure, LevelSolveOutcome, LevelSpec, evaluate_level};
pub mod motion;
mod motion_app;
pub mod music;
pub mod particles;
pub mod platformer;
pub use mp_audio as audio;
pub use mp_render as render;
pub use platformer::{MovingPlatform, PlatformerFeel};
mod prefab_spawn;
pub mod prelude;
pub mod render_stage;
pub use render_stage::{RenderStage, RenderStageFuture};
pub mod save;
pub mod save_migrate;
pub mod scenes;
mod script_scenes;
pub mod state_diff;
pub mod storage;
pub mod stroke;
mod stroke_geom;
pub mod tilemap;
pub mod tilemap_grid;
mod tilemap_ops;
pub use tilemap_ops::y_sort_depth;
pub mod timeline;
pub mod transition;
pub mod tween;
pub mod tween_pool;
pub mod ui;

pub use runtime_assets::{MAX_DATA_BYTES, TextureUpload};
pub use storage::MemoryStorage;
pub use ui::{
    HitMap, HitTarget, UiTree, WidgetEvent, WidgetEventSink, WidgetKind, WidgetSet, WidgetSlot,
};

/// Ordered phases of one fixed 60 Hz tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FixedStage {
    /// Read input and enqueue spawn/work decisions.
    PreUpdate,
    /// Gameplay, movement, spawning, and collision.
    Update,
    /// Cleanup, despawning, and presentation side effects.
    PostUpdate,
}

/// A deterministic fixed-tick system. Registration order is execution order.
pub type FixedSystem = fn(&mut GameApp);

/// Optional zero-dependency runtime extension hook (used by opt-in scripting).
///
/// [`RuntimeHook::snapshot_state`] is invoked lazily only inside
/// [`GameApp::snapshot`], never on the 60 Hz fixed-tick path.
pub trait RuntimeHook: Send + 'static {
    /// Optional one-shot initialization invoked before rendering tick 0.
    fn on_init(&mut self, _app: &mut GameApp) {}

    /// On fixed tick.
    fn on_fixed_tick(&mut self, app: &mut GameApp);

    /// Snapshot state.
    fn snapshot_state(&self) -> Option<Value> {
        None
    }

    /// Used memory.
    fn used_memory(&self) -> usize {
        0
    }

    /// Drain optional fixed-capacity host log records into caller-owned buffers.
    /// Returns copied record count and fills `record_lengths[..count]` with byte
    /// lengths in `bytes`; implementations may retain whole records that do not fit.
    fn drain_logs(&mut self, _bytes: &mut [u8], _record_lengths: &mut [usize]) -> usize {
        0
    }

    /// Hot-reload script callbacks in place while preserving live state.
    fn reload_script(&mut self, _name: &str, _source: &str) -> Result<(), String> {
        Ok(())
    }

    /// Return the most recent fatal script load, init, or tick error without allocating.
    fn last_error(&self) -> Option<&str> {
        None
    }

    /// Return `true` if the most recent fixed tick encountered a script error.
    fn last_tick_had_error(&self) -> bool {
        false
    }

    /// Number of VM interrupt callbacks executed during the most recent fixed tick.
    fn last_tick_instructions(&self) -> u32 {
        0
    }

    /// Configured per-tick VM instruction watchdog limit (`0` if uninstrumented).
    fn instruction_limit(&self) -> u32 {
        0
    }
}

/// A hook that registers components and systems before scene entities load.
pub trait GamePlugin: Send + Sync + 'static {
    /// Register.
    fn register(&self, app: &mut GameApp);

    /// Called once during [`GameApp::build`] immediately after scene entities
    /// have loaded (before tick 1). Use this hook to inspect or mutate authored
    /// scene entities such as `Tilemap` rows during startup.
    fn on_scene_loaded(&self, _app: &mut GameApp) {}

    /// Optional procedural/predecoded clips created during host setup. The
    /// default keeps declarative projects and headless simulation silent.
    fn audio_bank(&self) -> Option<Arc<ClipBank>> {
        None
    }

    /// Optional level list verified by `mp verify-levels`.
    fn levels(&self) -> Vec<LevelSpec> {
        Vec::new()
    }

    /// Deterministic solver invoked by `mp verify-levels` for each level id.
    fn solve_level(&self, _level_id: &str) -> LevelSolveOutcome {
        LevelSolveOutcome::Unsolvable {
            reason: "no level solver implemented".to_owned(),
        }
    }

    /// Optional custom render stage executed before the 2D sprite and UI passes.
    ///
    /// Returning `None` (the default) keeps pure 2D games free of any 3D or
    /// custom pipeline overhead. Inside `RenderStage::prepare`, use
    /// `app.unscaled_dt()` or `app.world_dt()` instead of
    /// `std::time::Instant::now()` (which panics on `wasm32-unknown-unknown`).
    fn render_stage(
        &self,
        _backend: &mut dyn mp_render::GpuBackend,
        _format: mp_render::TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {
        None
    }

    /// Optional async render-stage initializer used by browser (`wasm32`) and
    /// async hosts so stages can validate WGSL and pipelines via
    /// [`mp_render::AsyncGpuBackend`] (`Renderer3D::new_async`,
    /// `Renderer2D::new_async`).
    ///
    /// The default implementation delegates to [`Self::render_stage`], keeping
    /// all existing plugins backwards-compatible. Inside `RenderStage::prepare`,
    /// use `app.unscaled_dt()` or `app.world_dt()` instead of
    /// `std::time::Instant::now()` (which panics on `wasm32-unknown-unknown`).
    fn render_stage_async<'a>(
        &'a self,
        mut backend: mp_render::AsyncBackend<'a>,
        format: mp_render::TextureFormat,
    ) -> RenderStageFuture<'a> {
        Box::pin(async move { self.render_stage(&mut backend, format) })
    }

    /// Optional Back-press hook invoked before the host defaults to
    /// `UiCommand::ExitToHome` or `FinishActivity`. Return `true` to consume.
    fn on_back_press(&self, _app: &mut GameApp) -> bool {
        false
    }

    /// Optional lifecycle hook invoked for `Pause`, `Stop`, and `Destroy`
    /// before the host drains storage requests and flushes to disk.
    fn on_lifecycle(&self, _app: &mut GameApp, _event: mp_platform::LifecycleEvent) {}
}

/// Built-in declarative scene components.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeclarativePlugin;

impl GamePlugin for DeclarativePlugin {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<Transform>("Transform");
        app.register_component::<Camera2D>("Camera2D");
        app.register_component::<mp_schema::Parent>("Parent");
        app.register_component::<ShapeSdf>("ShapeSdf");
        app.register_component::<SpriteRenderer>("SpriteRenderer");
        app.register_component::<mp_schema::SpriteOptions>("SpriteOptions");
        app.register_component::<NineSlice>("NineSlice");
        app.register_component::<TextMsdf>("TextMsdf");
        app.register_component::<mp_schema::ScreenSpace>("ScreenSpace");
        app.register_component::<mp_schema::Visible>("Visible");
        app.register_component::<mp_schema::Collider2d>("Collider2d");
        app.register_component::<Tilemap>("Tilemap");
        app.register_component::<mp_schema::Material2d>("Material2d");
        app.register_component::<mp_schema::Mesh3D>("Mesh3D");
        app.register_component::<mp_schema::Camera3DComponent>("Camera3D");
        app.register_component::<mp_schema::CustomData>("Custom");
    }
}

/// Strongly typed touch phase shared by replay files and live platform input.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TouchPhase {
    #[default]
    /// Down variant.
    Down,
    /// Move variant.
    Move,
    /// Up variant.
    Up,
    /// Cancel variant.
    Cancel,
}

/// One pointer or keyboard sample in an input replay script.
#[derive(Clone, Debug, PartialEq)]
pub struct InputEvent {
    /// Tick.
    pub tick: u64,
    /// Stable id to move. When omitted, an entity named `player` is moved.
    pub target: Option<u64>,
    /// Optional widget or entity name resolved during replay (takes precedence when set).
    pub target_name: Option<String>,
    /// X component (defaults to `0.0` for keyboard events).
    pub x: f32,
    /// Y component (defaults to `0.0` for keyboard events).
    pub y: f32,
    /// Touch phase (`Down`/`Up` for keyboard `key_down`/`key_up`).
    pub phase: TouchPhase,
    /// Multi-touch pointer id. Single-pointer scripts omit it and keep `0`.
    pub pointer_id: u32,
    /// Optional explicit event time in microseconds.
    ///
    /// Omit it for a deterministic stamp derived from `tick`, which keeps
    /// locked hashes stable and replays byte-identical. Set it only when the
    /// script must model a real sub-tick delay.
    pub timestamp_us: Option<u64>,
    /// Optional DOM `KeyboardEvent.code` for `key_down` / `key_up` replay events.
    pub key: Option<String>,
    /// Optional gamepad slot index (`0..MAX_GAMEPADS`) for gamepad replay events.
    pub pad: Option<usize>,
    /// Optional gamepad button for `phase: "gamepad_button"`.
    pub button: Option<gamepad::GamepadButton>,
    /// Optional pressed state for `phase: "gamepad_button"`.
    pub pressed: Option<bool>,
    /// Optional gamepad axis for `phase: "gamepad_axis"`.
    pub axis: Option<gamepad::GamepadAxis>,
    /// Optional normalized axis value for `phase: "gamepad_axis"`.
    pub value: Option<f32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputEventSerde {
    tick: u64,
    #[serde(default)]
    target: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target_name: Option<String>,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    phase: Option<String>,
    #[serde(default)]
    pointer_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timestamp_us: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pad: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    button: Option<gamepad::GamepadButton>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pressed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    axis: Option<gamepad::GamepadAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<f32>,
}

impl Serialize for InputEvent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        if let Some(button) = self.button {
            let pressed = self.pressed.unwrap_or(self.phase == TouchPhase::Down);
            let pad = self.pad.unwrap_or(0);
            let len = if self.timestamp_us.is_some() { 6 } else { 5 };
            let mut map = serializer.serialize_map(Some(len))?;
            map.serialize_entry("tick", &self.tick)?;
            map.serialize_entry("phase", "gamepad_button")?;
            map.serialize_entry("pad", &pad)?;
            map.serialize_entry("button", &button)?;
            map.serialize_entry("pressed", &pressed)?;
            if let Some(ts) = self.timestamp_us {
                map.serialize_entry("timestamp_us", &ts)?;
            }
            map.end()
        } else if let Some(axis) = self.axis {
            let value = self.value.unwrap_or(0.0);
            let pad = self.pad.unwrap_or(0);
            let len = if self.timestamp_us.is_some() { 6 } else { 5 };
            let mut map = serializer.serialize_map(Some(len))?;
            map.serialize_entry("tick", &self.tick)?;
            map.serialize_entry("phase", "gamepad_axis")?;
            map.serialize_entry("pad", &pad)?;
            map.serialize_entry("axis", &axis)?;
            map.serialize_entry("value", &value)?;
            if let Some(ts) = self.timestamp_us {
                map.serialize_entry("timestamp_us", &ts)?;
            }
            map.end()
        } else if let Some(key) = &self.key {
            let phase = match self.phase {
                TouchPhase::Down => "key_down",
                TouchPhase::Up => "key_up",
                _ => {
                    return Err(serde::ser::Error::custom(
                        "keyboard InputEvent phase must be Down or Up",
                    ));
                }
            };
            let len = if self.timestamp_us.is_some() { 4 } else { 3 };
            let mut map = serializer.serialize_map(Some(len))?;
            map.serialize_entry("tick", &self.tick)?;
            map.serialize_entry("phase", phase)?;
            map.serialize_entry("key", key)?;
            if let Some(ts) = self.timestamp_us {
                map.serialize_entry("timestamp_us", &ts)?;
            }
            map.end()
        } else {
            let len = 6
                + usize::from(self.target_name.is_some())
                + usize::from(self.timestamp_us.is_some());
            let mut map = serializer.serialize_map(Some(len))?;
            map.serialize_entry("tick", &self.tick)?;
            map.serialize_entry("target", &self.target)?;
            if let Some(name) = &self.target_name {
                map.serialize_entry("target_name", name)?;
            }
            map.serialize_entry("x", &self.x)?;
            map.serialize_entry("y", &self.y)?;
            map.serialize_entry("phase", &self.phase)?;
            map.serialize_entry("pointer_id", &self.pointer_id)?;
            if let Some(ts) = self.timestamp_us {
                map.serialize_entry("timestamp_us", &ts)?;
            }
            map.end()
        }
    }
}

impl<'de> Deserialize<'de> for InputEvent {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = InputEventSerde::deserialize(deserializer)?;
        let (phase, key, pad, button, pressed, axis, value) =
            match raw.phase.as_deref() {
                Some("gamepad_button") => {
                    let button = raw.button.ok_or_else(|| {
                        serde::de::Error::custom("gamepad_button requires `button`")
                    })?;
                    let pressed = raw.pressed.ok_or_else(|| {
                        serde::de::Error::custom("gamepad_button requires `pressed`")
                    })?;
                    let phase = if pressed {
                        TouchPhase::Down
                    } else {
                        TouchPhase::Up
                    };
                    (
                        phase,
                        None,
                        Some(raw.pad.unwrap_or(0)),
                        Some(button),
                        Some(pressed),
                        None,
                        None,
                    )
                }
                Some("gamepad_axis") => {
                    let axis = raw
                        .axis
                        .ok_or_else(|| serde::de::Error::custom("gamepad_axis requires `axis`"))?;
                    let value = raw
                        .value
                        .ok_or_else(|| serde::de::Error::custom("gamepad_axis requires `value`"))?;
                    if !value.is_finite() {
                        return Err(serde::de::Error::custom(
                            "gamepad_axis `value` must be finite",
                        ));
                    }
                    (
                        TouchPhase::Move,
                        None,
                        Some(raw.pad.unwrap_or(0)),
                        None,
                        None,
                        Some(axis),
                        Some(value),
                    )
                }
                Some("key_down") => {
                    let key = raw.key.filter(|k| !k.is_empty()).ok_or_else(|| {
                        serde::de::Error::custom("key_down requires non-empty `key`")
                    })?;
                    (TouchPhase::Down, Some(key), None, None, None, None, None)
                }
                Some("key_up") => {
                    let key = raw.key.filter(|k| !k.is_empty()).ok_or_else(|| {
                        serde::de::Error::custom("key_up requires non-empty `key`")
                    })?;
                    (TouchPhase::Up, Some(key), None, None, None, None, None)
                }
                other => {
                    if raw.key.is_some() {
                        return Err(serde::de::Error::custom(
                            "`key` is only valid with phase `key_down` or `key_up`",
                        ));
                    }
                    let phase = match other {
                        None | Some("down") => TouchPhase::Down,
                        Some("move") => TouchPhase::Move,
                        Some("up") => TouchPhase::Up,
                        Some("cancel") => TouchPhase::Cancel,
                        Some(bad) => {
                            return Err(serde::de::Error::unknown_variant(
                                bad,
                                &[
                                    "down",
                                    "move",
                                    "up",
                                    "cancel",
                                    "key_down",
                                    "key_up",
                                    "gamepad_button",
                                    "gamepad_axis",
                                ],
                            ));
                        }
                    };
                    (phase, None, None, None, None, None, None)
                }
            };
        Ok(Self {
            tick: raw.tick,
            target: raw.target,
            target_name: raw.target_name.filter(|s| !s.is_empty()),
            x: raw.x,
            y: raw.y,
            phase,
            pointer_id: raw.pointer_id,
            timestamp_us: raw.timestamp_us,
            key,
            pad,
            button,
            pressed,
            axis,
            value,
        })
    }
}

/// One live multi-touch sample, ingested at the next tick boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchEvent {
    /// Pointer identifier.
    pub pointer_id: u32,
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Phase.
    pub phase: TouchPhase,
    /// Event time in microseconds, monotonic within one run.
    ///
    /// Android reports `MotionEvent.getEventTime()` (nanoseconds since boot)
    /// divided by 1,000; the desktop backend counts from the first sample; a
    /// replay script derives it from the tick. Compare two events from the same
    /// run to measure input latency, never across runs.
    pub timestamp_us: u64,
}

/// Canonical pointer identifier for the primary mouse or first touch pointer.
pub const PRIMARY_POINTER_ID: u32 = 0;

/// Built-in action names allowed in [`InputScript::held`] without redeclaration.
pub const BUILTIN_ACTIONS: &[&str] = &[
    "tap",
    "hold",
    "drag",
    "move_left",
    "move_right",
    "move_up",
    "move_down",
    "jump",
    "confirm",
    "cancel",
];

/// A tick-stamped held-input interval shared by `mp playtest`, `mp sim`, and `mp record`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HeldInput {
    /// Start tick.
    pub start_tick: u64,
    /// End tick.
    pub end_tick: u64,
    /// Action.
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// X component.
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Y component.
    pub y: Option<f32>,
}

/// JSON input script. Events are grouped by tick when installed.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InputScript {
    #[serde(default)]
    /// Events.
    pub events: Vec<InputEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Seed.
    pub seed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Date.
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Insets.
    pub insets: Option<SafeAreaInsets>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Stuck window.
    pub stuck_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Stuck threshold in pixels.
    pub stuck_threshold_px: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Held.
    pub held: Vec<HeldInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Defined actions.
    pub defined_actions: Vec<String>,
}

impl InputScript {
    /// Serialize the replay using the same serde contract accepted by `mp sim`.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Return `true` if at least one held interval covers `tick`.
    pub fn is_held_active(&self, tick: u64) -> bool {
        self.held
            .iter()
            .any(|h| tick >= h.start_tick && tick <= h.end_tick)
    }

    /// Validate that every `held[*].action` is either built-in or in `defined_actions`.
    pub fn unknown_actions(&self) -> Vec<String> {
        let mut unknown = Vec::new();
        for h in &self.held {
            let ok = BUILTIN_ACTIONS.contains(&h.action.as_str())
                || self.defined_actions.iter().any(|a| a == &h.action);
            if !ok && !unknown.contains(&h.action) {
                unknown.push(h.action.clone());
            }
        }
        unknown
    }
}

/// Why a scene could not be turned into a live world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// Invalid hierarchy variant.
    InvalidHierarchy(String),
    /// Duplicate camera variant.
    DuplicateCamera,
    /// Duplicate identifier variant.
    DuplicateId(u64),
    /// Asset variant.
    Asset(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::InvalidHierarchy(message) => f.write_str(message),
            BuildError::DuplicateCamera => {
                f.write_str("DUPLICATE_CAMERA: at most one Camera2D is allowed")
            }
            BuildError::DuplicateId(id) => write!(f, "duplicate entity id {id}"),
            BuildError::Asset(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for BuildError {}

/// CPU-only atlas metadata and its deterministic renderer texture slot.
#[derive(Clone, Debug)]
pub struct AtlasAsset {
    /// Original component reference used as the lookup key.
    pub reference: String,
    /// Resolved `.atlas.json` path passed to the asset source.
    pub meta_path: PathBuf,
    /// Resolved raw `.rgba` path passed to the asset source.
    pub image_path: PathBuf,
    /// Meta.
    pub meta: AtlasMeta,
    /// Slot 0 is reserved for the renderer's white texture.
    pub texture_slot_id: u32,
}

/// CPU-only MSDF metadata and its deterministic renderer texture slot.
#[derive(Clone, Debug)]
pub struct FontAsset {
    /// Reference.
    pub reference: String,
    /// Meta path.
    pub meta_path: PathBuf,
    /// Image path.
    pub image_path: PathBuf,
    /// Meta.
    pub meta: MsdfFontMeta,
    /// Texture slot identifier.
    pub texture_slot_id: u32,
}

type ExtractFn = fn(&mp_ecs::World, Entity) -> Option<Value>;

struct ComponentEntry {
    name: &'static str,
    extract: ExtractFn,
}

/// Type-erased serde hooks for registered components.
#[derive(Default)]
pub struct ComponentRegistry {
    entries: Vec<ComponentEntry>,
}

impl ComponentRegistry {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register.
    pub fn register<T>(&mut self, name: &'static str)
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        if self.entries.iter().any(|entry| entry.name == name) {
            // Unconditional: a duplicate registration means snapshots silently
            // keep the first extractor while the second type is ignored, which
            // is exactly the kind of bug a release-only log would hide.
            log::warn!("mp_runtime: component `{name}` registered twice, keeping the first");
            return;
        }
        self.entries.push(ComponentEntry {
            name,
            extract: extract_component::<T>,
        });
    }

    /// Contains.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|entry| entry.name == name)
    }

    /// Names.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|entry| entry.name)
    }

    fn snapshot_entity(&self, world: &mp_ecs::World, entity: Entity) -> BTreeMap<String, Value> {
        let mut components = BTreeMap::new();
        for entry in &self.entries {
            if let Some(value) = (entry.extract)(world, entity) {
                components.insert(entry.name.to_owned(), value);
            }
        }
        components
    }
}

fn extract_component<T>(world: &mp_ecs::World, entity: Entity) -> Option<Value>
where
    T: Serialize + Send + Sync + 'static,
{
    let component = world.get::<&T>(entity).ok()?;
    // `canonical_json` tags NaN/+Infinity/-Infinity per field; this fallback
    // only fires if `Serialize::serialize` itself returns an error.
    Some(canonical_json::to_value(&*component).unwrap_or_else(|err| {
        let mut info = serde_json::Map::new();
        info.insert(
            "type".to_owned(),
            Value::String(std::any::type_name::<T>().to_owned()),
        );
        info.insert("error".to_owned(), Value::String(err.to_string()));
        let mut marker = serde_json::Map::new();
        marker.insert("$serialize_error".to_owned(), Value::Object(info));
        Value::Object(marker)
    }))
}

/// Canonical snapshot of the whole simulation.
///
/// Snapshots are readable as well as writable so a test harness or an agent
/// can load a dumped state, diff it, and feed it to [`crate::state_diff`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    /// Always [`SNAPSHOT_SCHEMA_URL`]; ignored when reading.
    #[serde(rename = "$schema", skip_deserializing, default = "snapshot_schema")]
    pub schema: &'static str,
    /// Tick.
    pub tick: u64,
    /// Time seconds.
    pub time_seconds: f64,
    /// State hash.
    pub state_hash: String,
    /// Entities.
    pub entities: Vec<SnapshotEntity>,
    /// Lazily extracted script state; omitted when no scripting hook is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_state: Option<Value>,
    /// Opt-in serialized singleton resources; omitted when none are registered.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resources: BTreeMap<String, Value>,
}

fn snapshot_schema() -> &'static str {
    SNAPSHOT_SCHEMA_URL
}

#[derive(Clone, Debug, Serialize, Deserialize)]
/// Snapshot entity.
pub struct SnapshotEntity {
    /// Identifier.
    pub id: u64,
    #[serde(default)]
    /// Name.
    pub name: Option<String>,
    /// Components.
    pub components: BTreeMap<String, Value>,
}

/// Optional semantic state hint reported by gameplay to `mp playtest`.
///
/// Reset to [`PlaytestHint::Playing`] by `clear_scene_input()` and excluded
/// from snapshot JSON so simulation determinism hashes stay unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaytestHint {
    /// Normal active gameplay (default).
    #[default]
    Playing,
    /// Intentionally paused waiting for player input (suppresses stuck alarm).
    AwaitingInput,
    /// Legitimate victory terminal state.
    Won,
    /// Legitimate defeat/game-over terminal state.
    Lost,
    /// Intentionally paused menu/modal state (suppresses stuck alarm).
    Paused,
}

/// The deterministic app. All gameplay state lives here.
pub struct GameApp {
    scene: Scene,
    scene_path: PathBuf,
    /// Project root that scene asset references may not escape.
    asset_root: PathBuf,
    world: MpWorld,
    registry: ComponentRegistry,
    rng: DeterministicRng,
    /// Construction seed. Kept so a hot-reloaded scene rebuilds its effect
    /// RNG from the same sequence a clean run would use.
    seed: u64,
    tick: u64,
    camera: Camera2D,
    camera_rig: CameraRig,
    time_control: TimeControl,
    unscaled_systems: Vec<FixedSystem>,
    names: BTreeMap<StableId, Option<String>>,
    scene_owned: BTreeSet<StableId>,
    custom_data: BTreeMap<StableId, mp_schema::CustomData>,
    input: BTreeMap<u64, Vec<InputEvent>>,
    fixed_systems: BTreeMap<FixedStage, Vec<FixedSystem>>,
    pending_touches: Vec<TouchEvent>,
    tick_touches: Vec<TouchEvent>,
    buffered_touches: touch_buffer::TouchBuffer,
    gestures: GestureRecognizer,
    strokes: stroke::StrokeBuffer,
    collision_diagnostics: std::cell::RefCell<collision::CollisionWorld>,
    ui_events: ui::WidgetEventSink,
    ui_events_unscaled_seen: usize,
    in_unscaled_step: bool,
    capture_escape: bool,
    exclusive_modals: bool,
    ui_mutations: Box<ui::UiMutations>,
    ui_badges: Vec<ui::Badge>,
    ui_widget_names: Vec<Option<String>>,
    ui_widget_ids: BTreeMap<String, u16>,
    next_badge_handle: u64,
    headless: bool,
    safe_area: SafeAreaInsets,
    surface_size: Option<[u32; 2]>,
    atlases: BTreeMap<String, AtlasAsset>,
    fonts: BTreeMap<String, FontAsset>,
    texture_slots: runtime_assets::TextureSlotAllocator,
    asset_source: Option<Arc<dyn AssetSource>>,
    audio: Option<AudioHandle>,
    audio_trace: audio_trace::AudioTrace,
    music: Option<music::MusicStage>,
    /// Device frames rendered at the previous automatic music pump.
    music_pump_frame: u64,
    id_scratch: Vec<StableId>,
    storage: storage::MemoryStorage,
    fx: fx::FxState,
    motion: Box<motion_app::MotionState>,
    /// Transition event produced by the most recent [`GameApp::step`].
    transition_event: transition::TransitionEvent,
    /// `Some` only under `mp sim`; keeps `utc_date()` reproducible.
    utc_date_override: Option<calendar::UtcDate>,
    host_requests: host_requests::HostRequests,
    scene_manager: scenes::SceneManager,
    utc_timestamp_override: Option<i64>,
    runtime_hook: Option<Box<dyn RuntimeHook>>,
    initial_frame_prepared: bool,
    held_actions: [[u8; 32]; 8],
    held_action_lens: [u8; 8],
    held_action_count: usize,
    missed_name_lookups: std::cell::Cell<u32>,
    keyboard: keyboard::KeyboardState,
    gamepad: gamepad::GamepadState,
    pointer_look: pointer_look::PointerLookState,
    pointer_ownership: pointer_owner::PointerOwnership,
    playtest_hint: PlaytestHint,
    overlay: overlay::OverlayState,
    resources: BTreeMap<std::any::TypeId, Box<dyn std::any::Any + Send + Sync>>,
    serialized_resources: BTreeMap<String, serialized_resources::SerializedResourceCodec>,
    phase: GamePhaseState,
    runtime_components: BTreeSet<std::any::TypeId>,
}

impl GameApp {
    /// Build a declarative app without reading assets or creating a GPU device.
    pub fn from_scene(scene: Scene, seed: u64) -> Result<Self, BuildError> {
        Self::build(
            scene,
            seed,
            None,
            PathBuf::from("scenes/main.scene.json"),
            None,
        )
    }

    /// Build an app and register one game plugin before loading entities.
    pub fn from_scene_with_plugin(
        scene: Scene,
        seed: u64,
        plugin: &dyn GamePlugin,
    ) -> Result<Self, BuildError> {
        Self::build(
            scene,
            seed,
            None,
            PathBuf::from("scenes/main.scene.json"),
            Some(plugin),
        )
    }

    /// Build an app and load CPU asset metadata through `source`.
    pub fn from_scene_with_source(
        scene: Scene,
        seed: u64,
        source: Arc<dyn AssetSource>,
        scene_path: impl Into<PathBuf>,
    ) -> Result<Self, BuildError> {
        Self::build(scene, seed, Some(source), scene_path.into(), None)
    }

    /// Build an app with a game plugin and CPU asset metadata.
    pub fn from_scene_with_source_and_plugin(
        scene: Scene,
        seed: u64,
        source: Arc<dyn AssetSource>,
        scene_path: impl Into<PathBuf>,
        plugin: &dyn GamePlugin,
    ) -> Result<Self, BuildError> {
        Self::build(scene, seed, Some(source), scene_path.into(), Some(plugin))
    }

    /// Load a `.scene.json` file from `scene_path` through `source` and build an app with `plugin`.
    pub fn from_scene_path_with_plugin(
        scene_path: impl AsRef<Path>,
        seed: u64,
        source: Arc<dyn AssetSource>,
        plugin: &dyn GamePlugin,
    ) -> Result<Self, BuildError> {
        let path = scene_path.as_ref();
        let bytes = source.read_bytes(path).map_err(|err| {
            BuildError::Asset(format!("failed to read scene `{}`: {err}", path.display()))
        })?;
        let scene: Scene = serde_json::from_slice(&bytes).map_err(|err| {
            BuildError::Asset(format!("failed to parse scene `{}`: {err}", path.display()))
        })?;
        Self::from_scene_with_source_and_plugin(scene, seed, source, path.to_path_buf(), plugin)
    }

    fn build(
        scene: Scene,
        seed: u64,
        source: Option<Arc<dyn AssetSource>>,
        scene_path: PathBuf,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<Self, BuildError> {
        let fx_state = fx::FxState::from_scene(&scene, seed);
        // Anchor containment on the source's namespace, not on the host working
        // directory: the APK asset table is virtual, so its scene paths stay
        // namespace-relative and `../assets/...` resolves inside the namespace.
        let (scene_path, asset_root) =
            mp_platform::assets::anchor_scene(source.as_deref(), &scene_path);
        let initial_camera = scene
            .root_entities
            .iter()
            .find_map(|entity| entity.components.camera_2d.clone())
            .unwrap_or_else(|| Camera2D::centered_on(scene.canvas.width, scene.canvas.height));
        let mut app = Self {
            time_control: TimeControl::default(),
            unscaled_systems: Vec::new(),
            camera_rig: CameraRig::new(&initial_camera, seed),
            camera: Camera2D::centered_on(scene.canvas.width, scene.canvas.height),
            scene,
            scene_path,
            asset_root,
            world: MpWorld::new(),
            registry: ComponentRegistry::new(),
            rng: DeterministicRng::new(seed),
            seed,
            tick: 0,
            names: BTreeMap::new(),
            scene_owned: BTreeSet::new(),
            custom_data: BTreeMap::new(),
            input: BTreeMap::new(),
            fixed_systems: BTreeMap::new(),
            pending_touches: Vec::with_capacity(64),
            tick_touches: Vec::with_capacity(128),
            buffered_touches: touch_buffer::TouchBuffer::new(),
            gestures: GestureRecognizer::new(GestureConfig::default()),
            strokes: stroke::StrokeBuffer::new(StrokeConfig::default()),
            collision_diagnostics: std::cell::RefCell::new(collision::CollisionWorld::new()),
            ui_events: ui::WidgetEventSink::new(),
            ui_events_unscaled_seen: 0,
            in_unscaled_step: false,
            capture_escape: false,
            exclusive_modals: false,
            ui_mutations: Box::default(),
            ui_badges: Vec::new(),
            ui_widget_names: Vec::new(),
            ui_widget_ids: BTreeMap::new(),
            next_badge_handle: u64::from(u16::MAX) + 1,
            headless: false,
            safe_area: SafeAreaInsets::ZERO,
            surface_size: None,
            atlases: BTreeMap::new(),
            fonts: BTreeMap::new(),
            texture_slots: runtime_assets::TextureSlotAllocator::new(),
            asset_source: source,
            audio: None,
            audio_trace: audio_trace::AudioTrace::disabled(),
            music: None,
            music_pump_frame: 0,
            id_scratch: Vec::with_capacity(256),
            storage: storage::MemoryStorage::new(),
            fx: fx_state,
            motion: Box::default(),
            transition_event: transition::TransitionEvent::None,
            utc_date_override: None,
            host_requests: host_requests::HostRequests::new(),
            scene_manager: scenes::SceneManager::new(),
            utc_timestamp_override: None,
            runtime_hook: None,
            initial_frame_prepared: false,
            held_actions: [[0; 32]; 8],
            held_action_lens: [0; 8],
            held_action_count: 0,
            missed_name_lookups: std::cell::Cell::new(0),
            keyboard: keyboard::KeyboardState::new(),
            gamepad: gamepad::GamepadState::new(),
            pointer_look: pointer_look::PointerLookState::new(),
            pointer_ownership: pointer_owner::PointerOwnership::new(),
            playtest_hint: PlaytestHint::Playing,
            overlay: overlay::OverlayState::new(),
            resources: BTreeMap::new(),
            serialized_resources: BTreeMap::new(),
            phase: GamePhaseState::new(),
            runtime_components: BTreeSet::new(),
        };
        app.ui_widget_names = collect_ui_widget_names(&app.scene);
        app.ui_widget_ids = build_ui_widget_ids(&app.ui_widget_names);
        // Expand prefabs and reserve scene IDs BEFORE `plugin.register` runs so
        // `app.spawn()` inside `register` cannot collide with scene entity IDs.
        let expanded = mp_schema::expand_prefab_instances(&app.scene).map_err(BuildError::Asset)?;
        if !expanded.is_empty() {
            app.scene.root_entities.extend(expanded);
            app.scene.instances.clear();
        }
        if let Some(max_id) = assign_ids(&app.scene.root_entities).into_iter().max() {
            app.world.reserve_through(StableId(max_id));
        }
        DeclarativePlugin.register(&mut app);
        if let Some(plugin) = plugin {
            plugin.register(&mut app);
        }
        app.load_entities()?;
        if let Some(plugin) = plugin {
            plugin.on_scene_loaded(&mut app);
        }
        app.load_initial_assets_preserving_preloaded()?;
        Ok(app)
    }

    /// Register component.
    pub fn register_component<T>(&mut self, name: &'static str)
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        self.registry.register::<T>(name);
    }

    /// Register a non-serializable runtime-only component type (Any-erased).
    pub fn register_runtime_component<T: Send + Sync + 'static>(&mut self) {
        self.runtime_components.insert(std::any::TypeId::of::<T>());
    }

    /// Return `true` if runtime-only component `T` was registered via [`GameApp::register_runtime_component`].
    pub fn has_runtime_component<T: 'static>(&self) -> bool {
        self.runtime_components
            .contains(&std::any::TypeId::of::<T>())
    }

    /// Insert or replace a singleton resource on this app.
    pub fn insert_resource<T: Send + Sync + 'static>(&mut self, value: T) -> Option<T> {
        self.resources
            .insert(std::any::TypeId::of::<T>(), Box::new(value))
            .and_then(|old| old.downcast::<T>().ok().map(|b| *b))
    }

    /// Borrow a singleton resource by type.
    pub fn resource<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.resources
            .get(&std::any::TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    /// Mutably borrow a singleton resource by type.
    pub fn resource_mut<T: Send + Sync + 'static>(&mut self) -> Option<&mut T> {
        self.resources
            .get_mut(&std::any::TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
    }

    /// Remove and return a singleton resource by type.
    pub fn remove_resource<T: Send + Sync + 'static>(&mut self) -> Option<T> {
        self.resources
            .remove(&std::any::TypeId::of::<T>())
            .and_then(|b| b.downcast::<T>().ok().map(|b| *b))
    }

    /// Find an entity handle by its scene name.
    pub fn find(&self, name: &str) -> Option<Entity> {
        self.find_named(name).and_then(|id| self.world.entity(id))
    }

    /// Insert a single component onto an entity without unary-tuple `(T,)` syntax.
    pub fn insert_component<T: mp_ecs::Component>(
        &mut self,
        entity: Entity,
        component: T,
    ) -> Result<(), mp_ecs::NoSuchEntity> {
        self.world.world_mut().insert_one(entity, component)
    }

    /// Borrow a single component from an entity without triple-`Option` boilerplate.
    pub fn try_get<T: mp_ecs::Component>(&self, entity: Entity) -> Option<mp_ecs::Ref<'_, T>> {
        self.world.world().get::<&T>(entity).ok()
    }

    /// Mutably borrow a single component from an entity without triple-`Option` boilerplate.
    pub fn try_get_mut<T: mp_ecs::Component>(
        &mut self,
        entity: Entity,
    ) -> Option<mp_ecs::RefMut<'_, T>> {
        self.world.world_mut().get::<&mut T>(entity).ok()
    }

    /// Run a closure with mutable access to a single component on `entity`, avoiding borrow fights.
    pub fn with_entity_mut<T: mp_ecs::Component, R>(
        &mut self,
        entity: Entity,
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let mut comp = self.world.world_mut().get::<&mut T>(entity).ok()?;
        Some(f(&mut comp))
    }

    /// Return `true` while the named canonical key code (e.g. `"ArrowRight"`, `"KeyW"`) is held.
    pub fn is_key_down(&self, code: &str) -> bool {
        self.keyboard.is_key_down(code)
    }

    /// Return `true` if `code` was pressed during the current tick.
    pub fn is_key_just_pressed(&self, code: &str) -> bool {
        self.keyboard.is_key_just_pressed(code)
    }

    /// Discrete keyboard transitions recorded during the current frame.
    pub fn key_events(&self) -> &[keyboard::KeyEvent] {
        self.keyboard.key_events()
    }

    /// Iterate over all currently held canonical key codes.
    pub fn keys_pressed(&self) -> impl Iterator<Item = &str> {
        self.keyboard.keys_pressed()
    }

    /// Record a key-down event from the host platform.
    pub fn on_key_down(&mut self, code: &str) {
        self.keyboard.on_key_down(code);
    }

    /// Record a key-up event from the host platform.
    pub fn on_key_up(&mut self, code: &str) {
        self.keyboard.on_key_up(code);
    }

    /// Clear all held and just-pressed keys (e.g. on window blur/focus loss).
    pub fn clear_keys(&mut self) {
        self.keyboard.clear();
    }

    /// Record gamepad connection state for slot `pad` (`0..gamepad::MAX_GAMEPADS`).
    pub fn on_gamepad_connected(&mut self, pad: usize, connected: bool) {
        self.gamepad.on_connected(pad, connected);
    }

    /// Record a gamepad button press or release on slot `pad`.
    pub fn on_gamepad_button(&mut self, pad: usize, button: gamepad::GamepadButton, pressed: bool) {
        self.gamepad.on_button(pad, button, pressed);
    }

    /// Record a raw gamepad axis value on slot `pad` (finite-guarded and clamped).
    pub fn on_gamepad_axis(&mut self, pad: usize, axis: gamepad::GamepadAxis, value: f32) {
        self.gamepad.on_axis(pad, axis, value);
    }

    /// Return `true` if gamepad slot `pad` is currently connected.
    pub fn is_gamepad_connected(&self, pad: usize) -> bool {
        self.gamepad.is_connected(pad)
    }

    /// Return `true` while `button` is held on gamepad slot `pad`.
    pub fn is_gamepad_button_down(&self, pad: usize, button: gamepad::GamepadButton) -> bool {
        self.gamepad.is_button_down(pad, button)
    }

    /// Return `true` if `button` was pressed on gamepad slot `pad` during the current tick.
    pub fn is_gamepad_button_just_pressed(
        &self,
        pad: usize,
        button: gamepad::GamepadButton,
    ) -> bool {
        self.gamepad.is_button_just_pressed(pad, button)
    }

    /// Return the deadzoned axis value on gamepad slot `pad` using the default deadzone (`0.15`).
    pub fn gamepad_axis(&self, pad: usize, axis: gamepad::GamepadAxis) -> f32 {
        self.gamepad.axis(pad, axis)
    }

    /// Return the axis value on gamepad slot `pad` using an explicit deadzone.
    pub fn gamepad_axis_with_deadzone(
        &self,
        pad: usize,
        axis: gamepad::GamepadAxis,
        deadzone: f32,
    ) -> f32 {
        self.gamepad.axis_with_deadzone(pad, axis, deadzone)
    }

    /// Accumulate a relative mouse delta for the current simulation tick.
    ///
    /// Non-finite values are ignored. Deltas survive pause/hitstop until the
    /// next active `FixedStage` tick finishes.
    pub fn on_mouse_delta(&mut self, dx: f32, dy: f32) {
        self.pointer_look.on_mouse_delta(dx, dy);
    }

    /// Return the accumulated `[dx, dy]` mouse delta for the current tick.
    pub fn mouse_delta(&self) -> [f32; 2] {
        self.pointer_look.mouse_delta()
    }

    /// Accumulate a normalized mouse wheel / scroll delta for the current simulation tick.
    ///
    /// Non-finite values are ignored. Deltas survive pause/hitstop until the
    /// next active `FixedStage` tick finishes and are reset on scene transitions.
    pub fn on_wheel(&mut self, dx: f32, dy: f32) {
        self.pointer_look.on_wheel(dx, dy);
    }

    /// Return the accumulated `[dx, dy]` mouse wheel / scroll delta for the current tick.
    pub fn wheel_delta(&self) -> [f32; 2] {
        self.pointer_look.wheel_delta()
    }

    /// Request or release pointer lock on hosts that support it.
    pub fn set_pointer_lock_requested(&mut self, locked: bool) {
        self.pointer_look.set_pointer_lock_requested(locked);
    }

    /// Return `true` when gameplay currently requests pointer lock.
    pub fn pointer_lock_requested(&self) -> bool {
        self.pointer_look.pointer_lock_requested()
    }

    /// Record whether the host currently holds a pointer lock/grab.
    pub fn set_pointer_locked(&mut self, locked: bool) {
        self.pointer_look.set_pointer_locked(locked);
    }

    /// Return `true` when the host reports an active pointer lock/grab.
    pub fn is_pointer_locked(&self) -> bool {
        self.pointer_look.is_pointer_locked()
    }

    /// Record the latest logical hover cursor position (non-finite values are ignored).
    pub fn on_cursor_move(&mut self, x: f32, y: f32) {
        self.pointer_look.on_cursor_move(x, y);
    }

    /// Clear the hover cursor position (e.g. when the cursor leaves or loses focus).
    pub fn clear_cursor(&mut self) {
        self.pointer_look.clear_cursor();
    }

    /// Return the latest logical hover cursor position, if known.
    pub fn cursor_pos(&self) -> Option<[f32; 2]> {
        self.pointer_look.cursor_pos()
    }

    /// Claim `pointer_id` for logical control `slot` (`0..MAX_POINTER_SLOTS`).
    pub fn claim_pointer(&mut self, slot: u8, pointer_id: u32) -> bool {
        self.pointer_ownership.claim_pointer(slot, pointer_id)
    }

    /// Return the pointer id currently owned by logical `slot`, if any.
    pub fn pointer_for(&self, slot: u8) -> Option<u32> {
        self.pointer_ownership.pointer_for(slot)
    }

    /// Return the logical slot currently owning `pointer_id`, if any.
    pub fn owner_of(&self, pointer_id: u32) -> Option<u8> {
        self.pointer_ownership.owner_of(pointer_id)
    }

    /// Release whichever pointer is currently held by logical `slot`.
    pub fn release_pointer(&mut self, slot: u8) {
        self.pointer_ownership.release_pointer(slot);
    }

    /// Release `pointer_id` from whichever logical slot currently owns it.
    pub fn release_pointer_id(&mut self, pointer_id: u32) {
        self.pointer_ownership.release_pointer_id(pointer_id);
    }

    /// Release every logical pointer ownership slot.
    pub fn release_all_pointers(&mut self) {
        self.pointer_ownership.release_all_pointers();
    }

    /// Re-arm an empty logical `slot` from an unclaimed `Move` sample once
    /// movement from `anchor` exceeds `min_delta_px`.
    pub fn try_rearm_unclaimed_move(
        &mut self,
        slot: u8,
        pointer_id: u32,
        anchor: [f32; 2],
        current: [f32; 2],
        min_delta_px: f32,
    ) -> bool {
        self.pointer_ownership.try_rearm_unclaimed_move(
            slot,
            pointer_id,
            anchor,
            current,
            min_delta_px,
        )
    }

    /// Return the authored name of UI widget slot `widget` in O(1) without allocating.
    pub fn ui_widget_name(&self, widget: u16) -> Option<&str> {
        self.ui_widget_names
            .get(widget as usize)
            .and_then(Option::as_deref)
    }

    /// Set the semantic playtest outcome/state hint for `mp playtest`.
    pub fn set_playtest_hint(&mut self, hint: PlaytestHint) {
        self.playtest_hint = hint;
    }

    /// Return the current semantic playtest hint (defaults to [`PlaytestHint::Playing`]).
    pub fn playtest_hint(&self) -> PlaytestHint {
        self.playtest_hint
    }

    /// Configure whether desktop preview forwards `Escape` to gameplay instead of exiting.
    pub fn set_capture_escape(&mut self, capture: bool) {
        self.capture_escape = capture;
    }

    /// Return `true` when desktop preview should forward `Escape` to gameplay keys.
    pub fn captures_escape(&self) -> bool {
        self.capture_escape
    }

    /// Set persistent overlay text, or clear it with `None`.
    pub fn set_overlay_text(&mut self, text: Option<&str>) {
        self.overlay.set_text(text);
    }

    /// Show a self-clearing banner for `ttl_ticks` fixed ticks.
    pub fn show_banner(&mut self, text: &str, ttl_ticks: u32) {
        self.overlay.show_banner(text, ttl_ticks);
    }

    /// Return the currently visible overlay/banner text, if any.
    pub fn overlay_text(&self) -> Option<&str> {
        self.overlay.text()
    }

    /// Registry.
    pub fn registry(&self) -> &ComponentRegistry {
        &self.registry
    }

    /// Scene.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Scene path.
    pub fn scene_path(&self) -> &Path {
        &self.scene_path
    }

    /// World.
    pub fn world(&self) -> &MpWorld {
        &self.world
    }

    /// Mutable ECS access for game systems. Stable-id spawning should prefer
    /// [`GameApp::spawn`] so names and the id index remain consistent.
    pub fn world_mut(&mut self) -> &mut MpWorld {
        &mut self.world
    }

    /// Spawn with the next deterministic id.
    pub fn spawn(&mut self) -> (StableId, Entity) {
        let (id, entity) = self.world.spawn();
        self.names.insert(id, None);
        (id, entity)
    }

    /// Spawn a new entity with the next deterministic id and register its name
    /// so [`Self::find_named`] can locate it immediately.
    pub fn spawn_named(&mut self, name: &str) -> StableId {
        let (id, _entity) = self.spawn();
        self.set_name(id, Some(name.to_owned()));
        id
    }

    /// Spawn with an explicit stable id.
    pub fn spawn_with_id(&mut self, id: StableId) -> Option<Entity> {
        let entity = self.world.spawn_with_id(id)?;
        self.names.insert(id, None);
        self.scene_owned.remove(&id);
        Some(entity)
    }

    /// Despawn by stable id, removing its name and all components.
    pub fn despawn(&mut self, id: StableId) -> bool {
        self.cancel_entity_motion(id);
        self.names.remove(&id);
        self.scene_owned.remove(&id);
        self.custom_data.remove(&id);
        self.world.despawn(id)
    }

    /// Entity.
    pub fn entity(&self, id: StableId) -> Option<Entity> {
        self.world.entity(id)
    }

    /// Set name.
    pub fn set_name(&mut self, id: StableId, name: Option<String>) {
        self.names.insert(id, name);
    }

    /// Find named.
    pub fn find_named(&self, name: &str) -> Option<StableId> {
        let found = self.names.iter().find_map(|(id, candidate)| {
            candidate
                .as_deref()
                .filter(|value| *value == name)
                .map(|_| *id)
        });
        if found.is_none() {
            self.record_missed_name_lookup("entity", name);
        }
        found
    }

    pub(crate) fn record_missed_name_lookup(&self, kind: &str, name: &str) {
        let next = self.missed_name_lookups.get().saturating_add(1);
        self.missed_name_lookups.set(next);
        log::debug!("missed {kind} name lookup: `{name}` (total={next})");
    }

    /// Number of missed entity or UI widget name lookups recorded since creation or reset.
    pub fn missed_name_lookups(&self) -> u32 {
        self.missed_name_lookups.get()
    }

    /// Resets the missed name lookup counter to `0`.
    pub fn reset_missed_name_lookups(&self) {
        self.missed_name_lookups.set(0);
    }

    /// Tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Clear all active held actions (zero heap allocations).
    pub fn clear_held_actions(&mut self) {
        self.held_action_count = 0;
    }

    /// Mark a named action as held or released for the current tick (zero heap allocations).
    pub fn set_held_action(&mut self, action: &str, active: bool) {
        let bytes = action.as_bytes();
        if bytes.is_empty() || bytes.len() > 32 {
            return;
        }
        if let Some(idx) = (0..self.held_action_count)
            .find(|&i| &self.held_actions[i][..self.held_action_lens[i] as usize] == bytes)
        {
            if !active {
                let last = self.held_action_count - 1;
                self.held_actions[idx] = self.held_actions[last];
                self.held_action_lens[idx] = self.held_action_lens[last];
                self.held_action_count = last;
            }
            return;
        }
        if active && self.held_action_count < self.held_actions.len() {
            let idx = self.held_action_count;
            self.held_actions[idx][..bytes.len()].copy_from_slice(bytes);
            self.held_action_lens[idx] = bytes.len() as u8;
            self.held_action_count += 1;
        }
    }

    /// Return `true` if `action` is currently held via replay or host input.
    pub fn is_action_held(&self, action: &str) -> bool {
        let bytes = action.as_bytes();
        (0..self.held_action_count)
            .any(|i| &self.held_actions[i][..self.held_action_lens[i] as usize] == bytes)
    }

    /// Time seconds.
    pub fn time_seconds(&self) -> f64 {
        self.tick as f64 * mp_core::FIXED_TIMESTEP_SECS
    }

    /// Time control.
    pub fn time_control(&self) -> &TimeControl {
        &self.time_control
    }
    /// Time control mut.
    pub fn time_control_mut(&mut self) -> &mut TimeControl {
        &mut self.time_control
    }
    /// World delta time.
    pub fn world_dt(&self) -> f32 {
        self.time_control.world_dt()
    }
    /// Unscaled delta time.
    pub fn unscaled_dt(&self) -> f32 {
        self.time_control.unscaled_dt()
    }
    /// Set time scale.
    pub fn set_time_scale(&mut self, scale: f32) {
        self.time_control.set_time_scale(scale);
    }
    /// Hitstop.
    pub fn hitstop(&mut self, ticks: u32) {
        self.time_control.hitstop(ticks);
    }
    /// Request hitstop using `max(current_hitstop, ticks)` so simultaneous hits do not stack.
    pub fn request_hitstop_max(&mut self, ticks: u32) {
        self.time_control.hitstop(ticks);
    }
    /// Add unscaled system.
    pub fn add_unscaled_system(&mut self, system: FixedSystem) {
        self.unscaled_systems.push(system);
    }
    /// World transform.
    pub fn world_transform(&self, id: StableId) -> Option<Transform> {
        hierarchy::world_transform(&self.world, id)
    }

    /// Camera.
    pub fn camera(&self) -> &Camera2D {
        &self.camera
    }

    /// Camera rig.
    pub fn camera_rig(&self) -> &CameraRig {
        &self.camera_rig
    }
    /// Camera rig mut.
    pub fn camera_rig_mut(&mut self) -> &mut CameraRig {
        &mut self.camera_rig
    }

    /// RNG.
    pub fn rng(&self) -> &DeterministicRng {
        &self.rng
    }

    /// Deterministic PRNG access for game systems. Draw order must be stable.
    pub fn rng_mut(&mut self) -> &mut DeterministicRng {
        &mut self.rng
    }

    /// Install the game-thread audio owner. Headless simulations leave this
    /// unset, so no operating-system stream is ever opened by `mp sim`.
    pub fn set_audio(&mut self, audio: AudioHandle) {
        self.audio = Some(audio);
    }

    /// Game-thread audio commands for gameplay systems. Sending is lock-free;
    /// mixing remains exclusively in the backend callback.
    pub fn audio_mut(&mut self) -> Option<&mut AudioHandle> {
        self.audio.as_mut()
    }

    /// Returns deterministically sorted entity-name pairs currently overlapping
    /// in the 2D collision world (for `mp perceive`).
    pub fn physics_contact_pairs(&self) -> Vec<(String, String)> {
        let mut world = self.collision_diagnostics.borrow_mut();
        world.rebuild(&self.world);
        let mut pairs = Vec::new();
        world.overlap_pairs(&mut pairs);
        let mut out: Vec<(String, String)> = pairs
            .into_iter()
            .filter_map(|pair| {
                let a = self.names.get(&pair.a)?.as_ref()?.clone();
                let b = self.names.get(&pair.b)?.as_ref()?.clone();
                if a <= b { Some((a, b)) } else { Some((b, a)) }
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Enables or disables opt-in deterministic audio command tracing for headless
    /// verification and perception. Disabled by default with zero heap allocations.
    pub fn enable_audio_trace(&mut self, enabled: bool) {
        self.audio_trace.set_enabled(enabled);
    }

    /// Read-only access to the opt-in audio trace buffer.
    pub fn audio_trace(&self) -> &audio_trace::AudioTrace {
        &self.audio_trace
    }

    /// Records an audio command at the current simulation tick when tracing is enabled.
    pub fn record_audio_command(&mut self, cmd: mp_audio::AudioCommand) {
        if self.audio_trace.is_enabled() {
            self.audio_trace.record_command(self.tick, cmd);
        }
    }

    /// Opens an OGG/Vorbis track and streams it through the installed audio
    /// handle.
    ///
    /// Decoding stays on the game thread: [`GameApp::step`] pumps the stream
    /// automatically once one is open, so a game normally never calls
    /// [`GameApp::pump_music`] itself.
    /// Fails when no handle is installed or a stream is already open. Call
    /// [`GameApp::stop_music`] first to switch tracks.
    pub fn open_music_stream(&mut self, bytes: Vec<u8>) -> Result<(), music::MusicError> {
        if self.music.is_some() {
            return Err(music::MusicError::AlreadyStreaming);
        }
        let audio = self
            .audio
            .as_mut()
            .ok_or(music::MusicError::NoAudioHandle)?;
        // A failed open must not consume the ring: hand the feed back so the
        // caller can retry with a different track.
        let opened = {
            let feed = audio
                .take_stream_feed()
                .ok_or(music::MusicError::AlreadyStreaming)?;
            match mp_audio::MusicStream::from_bytes_checked(bytes, feed) {
                Ok(stream) => Ok(stream),
                Err((error, feed)) => {
                    audio.return_stream_feed(feed);
                    Err(error)
                }
            }
        };
        self.music = Some(music::MusicStage::new(
            opened.map_err(music::MusicError::from)?,
        ));
        Ok(())
    }

    /// The active stream's last failure, if it errored.
    ///
    /// [`GameApp::step`] records a pump failure instead of discarding it, so a
    /// game can surface the problem without watching its own log.
    pub fn music_error(&self) -> Option<&music::MusicError> {
        self.music.as_ref().and_then(|stage| stage.last_error())
    }

    /// The active music stream, if one is open.
    pub fn music_mut(&mut self) -> Option<&mut music::MusicStage> {
        self.music.as_mut()
    }

    /// Enable or disable seamless looping on the active music stream.
    pub fn set_music_looping(&mut self, looping: bool) -> bool {
        let Some(stage) = self.music.as_mut() else {
            return false;
        };
        stage.set_looping(looping);
        true
    }

    /// Decodes up to the stream budget into the music ring; returns frames
    /// pushed. A no-op when no stream is open.
    pub fn pump_music(&mut self) -> Result<usize, music::MusicError> {
        match self.music.as_mut() {
            Some(stage) => stage.pump(),
            None => Ok(0),
        }
    }

    /// Stops the active stream and gives its ring back to the audio handle.
    ///
    /// Safe to call when nothing streams. After it returns,
    /// [`GameApp::open_music_stream`] accepts a new track.
    pub fn stop_music(&mut self) -> Result<(), music::MusicError> {
        let Some(stage) = self.music.take() else {
            return Ok(());
        };
        let stream = stage.into_stream();
        if let Some(audio) = self.audio.as_mut() {
            // Drop the old tail before the next track starts.
            audio.return_stream_feed(stream.into_feed());
        }
        Ok(())
    }

    /// Decodes music for this tick, sizing the budget from device progress.
    ///
    /// A complete no-op when no stream is open, so headless simulations and the
    /// locked determinism hashes never touch audio.
    fn auto_pump_music(&mut self) {
        if self.music.is_none() {
            return;
        }
        let played = self
            .audio
            .as_ref()
            .map_or(0, |audio| audio.clock().frames_rendered());
        let delta = played.saturating_sub(self.music_pump_frame);
        self.music_pump_frame = played;
        let budget = (delta as usize).clamp(music::DEFAULT_PUMP_BUDGET, music::MAX_PUMP_BUDGET);
        if let Some(stage) = self.music.as_mut() {
            if stage.has_error() {
                return;
            }
            stage.set_budget(budget);
            if let Err(error) = stage.pump() {
                stage.record_error(error);
            }
        }
    }

    /// In-memory key/value store for save data. Deterministic: it never reads
    /// the disk, so `mp sim` stays reproducible.
    pub fn storage(&self) -> &storage::MemoryStorage {
        &self.storage
    }

    /// Mutable session-RAM [`storage::MemoryStorage`] handle for `save`/`delete`.
    ///
    /// Note: this store lives only in memory for the current run and is reset on
    /// restart. For cross-reload persistence (Web `localStorage`, Desktop files,
    /// Android encrypted storage), use [`Self::save_persistent`] /
    /// [`Self::load_persistent`] (or [`Self::request_storage`]) and poll
    /// [`Self::take_storage_reply`].
    pub fn storage_mut(&mut self) -> &mut storage::MemoryStorage {
        &mut self.storage
    }

    /// Queue a cross-reload persistent save request through the host storage service.
    ///
    /// Poll [`Self::take_storage_reply`] on subsequent ticks to observe completion.
    pub fn save_persistent(&mut self, key: &str, value: Vec<u8>) {
        self.request_storage(StorageRequest::Save {
            key: key.to_owned(),
            value,
        });
    }

    /// Queue a cross-reload persistent read request through the host storage service.
    ///
    /// Poll [`Self::take_storage_reply`] on subsequent ticks to observe the loaded bytes.
    pub fn load_persistent(&mut self, key: &str) {
        self.request_storage(StorageRequest::Read {
            key: key.to_owned(),
        });
    }

    /// Seek the active music stream deterministically to `seconds`.
    ///
    /// Returns `false` if no music stream is open, the stream errored, or
    /// `seconds` is non-finite.
    pub fn seek_music(&mut self, seconds: f32) -> bool {
        self.music
            .as_mut()
            .is_some_and(|stage| stage.seek_seconds(seconds))
    }

    /// UTC date this run observes.
    ///
    /// Android and desktop builds read the real clock. `mp sim` sets an
    /// override (2026-01-01 unless `--date` says otherwise) so a daily puzzle
    /// or seeded challenge replays identically.
    pub fn utc_date(&self) -> calendar::UtcDate {
        if let Some(seconds) = self.utc_timestamp_override {
            return calendar::civil_from_days(seconds.div_euclid(86_400));
        }
        self.utc_date_override
            .unwrap_or_else(calendar::live_utc_date)
    }

    /// Replaces the observed date; `None` restores the live clock.
    pub fn set_utc_date_override(&mut self, date: Option<calendar::UtcDate>) {
        self.utc_date_override = date;
        self.utc_timestamp_override = None;
    }

    /// Unix seconds; injectable for deterministic simulations.
    pub fn utc_timestamp_secs(&self) -> i64 {
        self.utc_timestamp_override.unwrap_or_else(|| {
            self.utc_date_override
                .map(|date| calendar::days_from_civil(date).saturating_mul(86_400))
                .unwrap_or_else(calendar::live_utc_timestamp_secs)
        })
    }

    /// Set utc timestamp override.
    pub fn set_utc_timestamp_override(&mut self, seconds: Option<i64>) {
        self.utc_timestamp_override = seconds;
    }

    /// Days since 1970-01-01 for [`GameApp::utc_date`].
    pub fn utc_day_index(&self) -> i64 {
        calendar::days_from_civil(self.utc_date())
    }

    /// Deterministic seed for the current UTC day.
    ///
    /// Same date and salt means the same seed on every device, which is what
    /// makes a "daily challenge" fair and a replay exact.
    pub fn daily_seed(&self, salt: u64) -> u64 {
        calendar::daily_seed(self.utc_date(), salt)
    }

    /// Safe area.
    pub fn safe_area(&self) -> SafeAreaInsets {
        self.safe_area
    }

    /// Set safe area.
    pub fn set_safe_area(&mut self, insets: SafeAreaInsets) {
        self.safe_area = insets;
    }

    /// Queue live input. The buffer is reused and drained only at a tick edge.
    pub fn push_touch_event(&mut self, event: TouchEvent) {
        self.pending_touches.push(event);
    }

    /// Strongly typed live and replay touches for the current tick.
    pub fn touch_events(&self) -> &[TouchEvent] {
        &self.tick_touches
    }

    /// Gestures recognized on the last positive simulation tick.
    pub fn gesture_events(&self) -> &[GestureEvent] {
        self.gestures.events()
    }

    /// Number of gesture events discarded after the fixed event buffer filled.
    /// This is a scalar counter and reading it performs no allocation.
    pub fn dropped_gesture_count(&self) -> u32 {
        self.gestures.dropped()
    }

    /// Samples discarded because the hitstop buffer was full.
    pub fn dropped_buffered_touches(&self) -> u32 {
        self.buffered_touches.dropped()
    }

    /// Gesture config.
    pub fn gesture_config(&self) -> GestureConfig {
        self.gestures.config()
    }

    /// Set gesture config.
    pub fn set_gesture_config(&mut self, config: GestureConfig) -> bool {
        self.gestures.set_config(config)
    }

    /// Strokes recognized on the last positive simulation tick.
    pub fn stroke_events(&self) -> &[StrokeEvent] {
        self.strokes.events()
    }

    /// Number of stroke events discarded after the fixed event buffer filled.
    pub fn dropped_stroke_events(&self) -> u32 {
        self.strokes.dropped()
    }

    /// Stroke config.
    pub fn stroke_config(&self) -> StrokeConfig {
        self.strokes.config()
    }

    /// Set stroke config.
    pub fn set_stroke_config(&mut self, config: StrokeConfig) -> bool {
        self.strokes.set_config(config)
    }

    /// Replace the sweep target table; returns how many valid targets were stored.
    pub fn set_sweep_targets(&mut self, targets: &[SweepTarget]) -> usize {
        self.strokes.set_sweep_targets(targets)
    }

    /// Simplified and grid-snapped path of the stroke drawn by `pointer_id`.
    pub fn stroke_path(&self, pointer_id: u32) -> &[[f32; 2]] {
        self.strokes.path(pointer_id)
    }

    /// Discard input buffered only while hitstop freezes the world.
    /// The newest 64 samples are retained; the oldest are dropped.
    pub fn clear_buffered_touches(&mut self) {
        self.buffered_touches.clear();
        self.gestures.clear();
        self.strokes.clear();
    }

    /// Widget events waiting for the next tick; readable by every fixed stage.
    /// Inside unscaled systems, only events not yet seen on an earlier tick are returned.
    pub fn ui_events(&self) -> &[ui::WidgetEvent] {
        let slice = self.ui_events.as_slice();
        if self.in_unscaled_step {
            let start = self.ui_events_unscaled_seen.min(slice.len());
            &slice[start..]
        } else {
            slice
        }
    }

    /// Route host touch/back events here. Drained only after fixed systems run.
    pub fn ui_events_mut(&mut self) -> &mut ui::WidgetEventSink {
        &mut self.ui_events
    }

    /// Register a fixed system. Systems run in insertion order per stage.
    pub fn add_fixed_system(&mut self, stage: FixedStage, system: FixedSystem) {
        self.fixed_systems.entry(stage).or_default().push(system);
    }

    /// Whether a compiled plugin registered any fixed systems.
    ///
    /// Declarative scenes have none, so the legacy pointer teleport remains
    /// available to the M1 preview. Compiled games always receive typed
    /// [`TouchEvent`]s and own their steering.
    pub fn has_fixed_systems(&self) -> bool {
        self.runtime_hook.is_some()
            || self
                .fixed_systems
                .values()
                .any(|systems| !systems.is_empty())
    }

    /// Install an optional [`RuntimeHook`] invoked during `FixedStage::Update`.
    pub fn set_runtime_hook(&mut self, hook: Box<dyn RuntimeHook>) {
        self.runtime_hook = Some(hook);
    }

    /// Return the most recent fatal script error from the installed [`RuntimeHook`], if any.
    pub fn script_error(&self) -> Option<&str> {
        self.runtime_hook
            .as_deref()
            .and_then(RuntimeHook::last_error)
    }

    /// Return `true` if the most recent fixed tick encountered a script error.
    pub fn last_tick_script_had_error(&self) -> bool {
        self.runtime_hook
            .as_deref()
            .is_some_and(RuntimeHook::last_tick_had_error)
    }

    /// Number of VM interrupt callbacks executed during the most recent fixed tick.
    pub fn last_tick_script_instructions(&self) -> u32 {
        self.runtime_hook
            .as_deref()
            .map_or(0, RuntimeHook::last_tick_instructions)
    }

    /// Configured per-tick VM instruction watchdog limit (`0` if uninstrumented).
    pub fn script_instruction_limit(&self) -> u32 {
        self.runtime_hook
            .as_deref()
            .map_or(0, RuntimeHook::instruction_limit)
    }

    /// Memory currently reported by the installed [`RuntimeHook`], or `0`.
    pub fn runtime_hook_used_memory(&self) -> usize {
        self.runtime_hook
            .as_deref()
            .map_or(0, RuntimeHook::used_memory)
    }

    /// Drain records from the installed runtime hook into caller-owned storage.
    /// Returns the number of records copied; record byte lengths are written to
    /// `record_lengths[..count]`. Hooks without log support return zero. The
    /// scripting hook uses a 64-record ring of 256-byte entries: writes truncate
    /// oversized records and overflow discards the oldest record.
    pub fn drain_runtime_hook_logs(
        &mut self,
        bytes: &mut [u8],
        record_lengths: &mut [usize],
    ) -> usize {
        self.runtime_hook
            .as_deref_mut()
            .map_or(0, |hook| hook.drain_logs(bytes, record_lengths))
    }

    /// Drain all queued runtime hook log records, emit each via
    /// `log::info!(target: "mp_script", ...)`, and forward the decoded UTF-8
    /// message to `sink`. Returns the number of drained records.
    pub fn emit_runtime_hook_logs_to<F: FnMut(&str)>(&mut self, mut sink: F) -> usize {
        if self.runtime_hook.is_none() {
            return 0;
        }
        let mut bytes = [0u8; 4096];
        let mut lengths = [0usize; 16];
        let mut total = 0usize;
        loop {
            let count = self.drain_runtime_hook_logs(&mut bytes, &mut lengths);
            if count == 0 {
                break;
            }
            let mut offset = 0usize;
            for &len in &lengths[..count] {
                let end = offset.saturating_add(len).min(bytes.len());
                let text = std::str::from_utf8(&bytes[offset..end]).unwrap_or("<invalid utf8>");
                log::info!(target: "mp_script", "{text}");
                sink(text);
                offset = end;
            }
            total = total.saturating_add(count);
        }
        total
    }

    /// Drain all queued runtime hook log records and emit each via
    /// `log::info!(target: "mp_script", ...)`. Returns the number of records.
    pub fn emit_runtime_hook_logs(&mut self) -> usize {
        self.emit_runtime_hook_logs_to(|_| {})
    }

    /// Hot-reload an active script hook without resetting ECS entities or state.
    pub fn reload_script(&mut self, name: &str, source: &str) -> Result<(), String> {
        match self.runtime_hook.as_deref_mut() {
            Some(hook) => hook.reload_script(name, source),
            None => Ok(()),
        }
    }

    fn run_fixed_systems(&mut self, stage: FixedStage, len: usize) {
        for index in 0..len {
            // Copy the next pointer out so the immutable borrow of the table
            // ends before the system runs with `&mut self`. No panicking index:
            // a system that unregisters its stage simply stops the walk.
            let next = if let Some(systems) = self.fixed_systems.get(&stage) {
                systems.get(index).copied()
            } else {
                None
            };
            let Some(system) = next else {
                break;
            };
            system(self);
        }
    }

    /// Replace the input replay script. Events apply at exact tick boundaries.
    pub fn set_input_script(&mut self, script: InputScript) {
        self.input.clear();
        for event in script.events {
            self.input.entry(event.tick).or_default().push(event);
        }
    }

    /// Queue one replay event as live input. This is used by headless hosts
    /// that need to let an authored UI consume a replay sample before the
    /// gameplay input path sees it.
    pub fn push_replay_event(&mut self, event: InputEvent) {
        self.push_replay_event_ref(&event);
    }

    pub(crate) fn push_replay_event_ref(&mut self, event: &InputEvent) {
        self.pending_touches.push(TouchEvent {
            pointer_id: event.pointer_id,
            x: event.x,
            y: event.y,
            phase: event.phase,
            timestamp_us: event
                .timestamp_us
                .unwrap_or(event.tick.saturating_mul(1_000_000) / 60),
        });
        if self.has_fixed_systems() || self.world_dt() == 0. {
            return;
        }
        let target = match event.target {
            Some(id) => Some(StableId(id)),
            None => self.find_named("player"),
        };
        let Some(id) = target else { return };
        let Some(entity) = self.world.entity(id) else {
            return;
        };
        if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
            transform.x = event.x;
            transform.y = event.y;
        }
    }

    /// Advance exactly one 60 Hz tick.
    ///
    /// The opening `debug_assert` catches any path that mutates the raw
    /// `hecs::World` without going through [`MpWorld`], which would silently
    /// desynchronize the stable-id index from entity storage.
    pub fn step(&mut self) {
        let [pre, update, post] = [
            FixedStage::PreUpdate,
            FixedStage::Update,
            FixedStage::PostUpdate,
        ]
        .map(|s| self.fixed_systems.get(&s).map_or(0, Vec::len));
        self.world.debug_assert_consistent();
        self.tick = self.tick.wrapping_add(1);
        self.phase.tick();
        self.time_control.begin_tick();
        let world_dt = self.world_dt();
        self.tick_touches.clear();
        self.gestures.clear_events();
        self.strokes.clear_events();
        self.ingest_live_touches();
        self.apply_input(self.tick);
        self.in_unscaled_step = true;
        for index in 0..self.unscaled_systems.len() {
            let system = self.unscaled_systems[index];
            system(self);
        }
        self.in_unscaled_step = false;
        self.ui_events_unscaled_seen = self.ui_events.len();
        if world_dt > 0. {
            let current = self.tick_touches.len();
            while let Some(event) = self.buffered_touches.pop() {
                self.tick_touches.push(event);
            }
            let deferred = self.tick_touches.len() - current;
            self.tick_touches.rotate_right(deferred);
            self.gestures.process(self.tick, &self.tick_touches);
            self.strokes.process(&self.tick_touches);
            if self.tick == 1 && self.initial_frame_prepared {
                // `prepare_initial_frame()` already ran `PreUpdate` before tick 1.
            } else {
                self.run_fixed_systems(FixedStage::PreUpdate, pre);
            }
            self.run_fixed_systems(FixedStage::Update, update);
            if let Some(mut hook) = self.runtime_hook.take() {
                hook.on_fixed_tick(self);
                self.runtime_hook = Some(hook);
            }
            if self.scene.demo_motion {
                self.demo_motion_tick();
            }
            self.run_fixed_systems(FixedStage::PostUpdate, post);
        } else if self.time_control.buffering_touches() {
            for event in &self.tick_touches {
                self.buffered_touches.push(*event);
            }
        } else {
            // Discard queued taps/moves while paused, but preserve terminal
            // releases (`Up`/`Cancel`) so active drags never stick on resume.
            self.buffered_touches.retain_terminal();
            for event in &self.tick_touches {
                if matches!(event.phase, TouchPhase::Up | TouchPhase::Cancel) {
                    self.buffered_touches.push(*event);
                }
            }
            self.gestures.clear();
            self.strokes.clear();
        }
        // Auto-wired declarative effects (presentation-only; inert when the
        // scene declares none, so locked hashes are untouched).
        let unscaled_dt = self.unscaled_dt();
        let transition_event = self.fx.step_scaled(&mut self.world, world_dt, unscaled_dt);
        if transition_event != transition::TransitionEvent::None {
            self.transition_event = transition_event;
        }
        self.step_motion(world_dt);
        if !self.time_control.buffering_touches() {
            self.flush_ui_detent_haptics();
        }
        self.apply_scene_requests(transition_event);
        if !self.time_control.buffering_touches() && world_dt > 0. {
            self.keyboard.end_tick();
            self.gamepad.end_tick();
            self.pointer_look.end_tick();
            self.overlay.tick();
        }
        // Keep the music ring ahead of the device. Inert without a stream.
        self.auto_pump_music();
        self.step_camera();
        // Input survives render-only frames, but is consumed by exactly one
        // fixed tick even when the host runs several catch-up ticks.
        if !self.time_control.buffering_touches() {
            self.ui_events.clear();
            self.ui_events_unscaled_seen = 0;
            self.host_requests.back = false;
        }
    }

    /// Take the transition event produced by the last step, leaving `None`.
    ///
    /// Hosts call this once per frame: `Swapped` asks for the next scene,
    /// `Finished` closes the transition overlay.
    pub fn take_transition_event(&mut self) -> transition::TransitionEvent {
        std::mem::take(&mut self.transition_event)
    }

    /// Run ticks.
    pub fn run_ticks(&mut self, count: u64) {
        for _ in 0..count {
            self.step();
        }
    }

    /// Run startup initialization and presentation once without advancing `tick`.
    ///
    /// Executes `FixedStage::PreUpdate`, `RuntimeHook::on_init`,
    /// `FixedStage::PostUpdate`, and `step_camera()` so `mp snap --tick 0`
    /// renders initialized state instead of raw authored JSON. Skips
    /// `FixedStage::Update` and `demo_motion_tick`, keeping `tick() == 0`.
    /// Idempotent and a no-op when `tick != 0`.
    pub fn prepare_initial_frame(&mut self) {
        if self.tick != 0 || self.initial_frame_prepared {
            return;
        }
        self.initial_frame_prepared = true;
        let pre = self
            .fixed_systems
            .get(&FixedStage::PreUpdate)
            .map_or(0, Vec::len);
        self.run_fixed_systems(FixedStage::PreUpdate, pre);
        if let Some(mut hook) = self.runtime_hook.take() {
            hook.on_init(self);
            self.runtime_hook = Some(hook);
        }
        let post = self
            .fixed_systems
            .get(&FixedStage::PostUpdate)
            .map_or(0, Vec::len);
        self.run_fixed_systems(FixedStage::PostUpdate, post);
        self.step_camera();
    }

    fn load_entities(&mut self) -> Result<(), BuildError> {
        let expanded =
            mp_schema::expand_prefab_instances(&self.scene).map_err(BuildError::Asset)?;
        if !expanded.is_empty() {
            self.scene.root_entities.extend(expanded);
            self.scene.instances.clear();
        }
        check_hierarchy(&self.scene)?;
        if self
            .scene
            .root_entities
            .iter()
            .filter(|e| e.components.camera_2d.is_some())
            .count()
            > 1
            || self
                .scene
                .root_entities
                .iter()
                .filter(|e| e.components.camera_3d.is_some())
                .count()
                > 1
        {
            return Err(BuildError::DuplicateCamera);
        }
        let assigned = assign_ids(&self.scene.root_entities);
        let mut seen = BTreeSet::new();
        for id in &assigned {
            if !seen.insert(*id) {
                return Err(BuildError::DuplicateId(*id));
            }
        }
        let definitions = self.scene.root_entities.clone();
        for (def, raw_id) in definitions.iter().zip(assigned) {
            self.spawn_scene_entity(StableId(raw_id), def)?;
        }
        Ok(())
    }

    fn spawn_scene_entity(&mut self, id: StableId, def: &EntityDef) -> Result<(), BuildError> {
        let Some(entity) = self.world.spawn_with_id(id) else {
            return Err(BuildError::DuplicateId(id.raw()));
        };
        self.names.insert(id, def.name.clone());
        self.scene_owned.insert(id);
        self.sync_scene_components(id, entity, def);
        Ok(())
    }

    /// Apply built-in component values while leaving custom components intact.
    fn sync_scene_components(&mut self, id: StableId, entity: Entity, def: &EntityDef) {
        sync_component(&mut self.world, entity, &def.components.transform);
        sync_component(&mut self.world, entity, &def.components.parent);
        sync_component(&mut self.world, entity, &def.components.camera_2d);
        sync_component(&mut self.world, entity, &def.components.shape_sdf);
        sync_component(&mut self.world, entity, &def.components.sprite_renderer);
        sync_component(&mut self.world, entity, &def.components.sprite_options);
        sync_component(&mut self.world, entity, &def.components.nine_slice);
        sync_component(&mut self.world, entity, &def.components.text_msdf);
        sync_component(&mut self.world, entity, &def.components.screen_space);
        sync_component(&mut self.world, entity, &def.components.visible);
        sync_component(&mut self.world, entity, &def.components.collider);
        sync_component(&mut self.world, entity, &def.components.tilemap);
        sync_component(&mut self.world, entity, &def.components.material_2d);
        sync_component(&mut self.world, entity, &def.components.mesh_3d);
        sync_component(&mut self.world, entity, &def.components.camera_3d);
        sync_component(&mut self.world, entity, &def.components.custom);
        if let Some(custom) = &def.components.custom {
            self.custom_data.insert(id, custom.clone());
        } else {
            self.custom_data.remove(&id);
        }
        if let Some(camera) = &def.components.camera_2d {
            self.camera = camera.clone();
        }
        if def.components.shape_sdf.is_some()
            || def.components.sprite_renderer.is_some()
            || def.components.nine_slice.is_some()
            || def.components.text_msdf.is_some()
            || def.components.collider.is_some()
            || def.components.tilemap.is_some()
            || def.components.material_2d.is_some()
        {
            self.ensure_transform(entity);
        }
    }

    fn ensure_transform(&mut self, entity: Entity) {
        if self.world.world().get::<&Transform>(entity).is_err() {
            let _ = self
                .world
                .world_mut()
                .insert_one(entity, Transform::default());
        }
    }

    /// Apply a new scene in place, keyed by `StableId`.
    ///
    /// Tick, replay input, RNG, and unregistered/custom components survive.
    /// Successful reload clears queued input, gesture state, UI events, and the
    /// Back latch. Built-in components are replaced or removed per entity.
    /// Duplicate ids are rejected before any mutation.
    pub fn reload_scene(&mut self, mut scene: Scene) -> Result<(), BuildError> {
        let expanded = mp_schema::expand_prefab_instances(&scene).map_err(BuildError::Asset)?;
        if !expanded.is_empty() {
            scene.root_entities.extend(expanded);
            scene.instances.clear();
        }
        check_hierarchy(&scene)?;
        if scene
            .root_entities
            .iter()
            .filter(|e| e.components.camera_2d.is_some())
            .count()
            > 1
            || scene
                .root_entities
                .iter()
                .filter(|e| e.components.camera_3d.is_some())
                .count()
                > 1
        {
            return Err(BuildError::DuplicateCamera);
        }
        let assigned = assign_ids(&scene.root_entities);
        let mut new_entities = BTreeMap::new();
        for (def, raw_id) in scene.root_entities.iter().zip(assigned.iter().copied()) {
            let id = StableId(raw_id);
            if new_entities.insert(id, def).is_some()
                || (self.world.entity(id).is_some() && !self.scene_owned.contains(&id))
            {
                return Err(BuildError::DuplicateId(raw_id));
            }
        }

        // Prepare fallible metadata before changing the live world.
        let mut next_slots = self.texture_slots.clone();
        let assets = if let Some(source) = self.asset_source.as_ref() {
            let base = self.scene_path.parent().unwrap_or(Path::new("."));
            Some(load_asset_metadata(
                &scene,
                &self.asset_root,
                base,
                source.as_ref(),
                (&self.atlases, &self.fonts),
                &mut next_slots,
            )?)
        } else {
            None
        };

        let removed: Vec<StableId> = self
            .scene_owned
            .iter()
            .copied()
            .filter(|id| !new_entities.contains_key(id))
            .collect();
        for id in removed {
            self.despawn(id);
        }
        // Reset to canvas-centered before syncing entities so any `Camera2D`
        // component in the reloaded scene overrides it, while removing
        // `Camera2D` falls back cleanly to centered.
        self.camera = Camera2D::centered_on(scene.canvas.width, scene.canvas.height);
        for (def, raw_id) in scene.root_entities.iter().zip(assigned) {
            let id = StableId(raw_id);
            if let Some(entity) = self.world.entity(id) {
                self.names.insert(id, def.name.clone());
                self.sync_scene_components(id, entity, def);
            } else {
                self.spawn_scene_entity(id, def)?;
            }
        }
        self.clear_motion();
        self.fx = fx::FxState::from_scene(&scene, self.seed);
        self.camera_rig.reload(&self.camera, self.seed);
        self.ui_widget_names = collect_ui_widget_names(&scene);
        self.ui_widget_ids = build_ui_widget_ids(&self.ui_widget_names);
        self.scene = scene;
        self.ui_badges.clear();
        self.scene_manager.reloaded();
        self.clear_scene_input();
        if let Some((atlases, fonts)) = assets {
            self.atlases = atlases;
            self.fonts = fonts;
            self.texture_slots = next_slots;
            self.sync_live_texture_slots();
        }
        Ok(())
    }

    /// Reload baked metadata after a scene or atlas/font edit. GPU upload is a
    /// separate renderer concern and is never required by this method.
    pub fn reload_assets(&mut self) -> Result<(), BuildError> {
        self.load_initial_assets()?;
        self.scene_manager.assets_changed();
        Ok(())
    }
    fn load_initial_assets_preserving_preloaded(&mut self) -> Result<(), BuildError> {
        let Some(source) = self.asset_source.clone() else {
            return Ok(());
        };
        let base = self
            .scene_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let mut next_slots = self.texture_slots.clone();
        let (mut atlases, mut fonts) = load_asset_metadata(
            &self.scene,
            &self.asset_root,
            &base,
            source.as_ref(),
            (&self.atlases, &self.fonts),
            &mut next_slots,
        )?;
        // Preserve any atlases or fonts preloaded inside `GamePlugin::register`.
        for (key, asset) in std::mem::take(&mut self.atlases) {
            atlases.entry(key).or_insert(asset);
        }
        for (key, asset) in std::mem::take(&mut self.fonts) {
            fonts.entry(key).or_insert(asset);
        }
        self.atlases = atlases;
        self.fonts = fonts;
        self.texture_slots = next_slots;
        self.sync_live_texture_slots();
        Ok(())
    }
    fn load_initial_assets(&mut self) -> Result<(), BuildError> {
        let Some(source) = self.asset_source.clone() else {
            return Ok(());
        };
        let base = self
            .scene_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let mut next_slots = self.texture_slots.clone();
        let (atlases, fonts) = load_asset_metadata(
            &self.scene,
            &self.asset_root,
            &base,
            source.as_ref(),
            (&self.atlases, &self.fonts),
            &mut next_slots,
        )?;
        self.atlases = atlases;
        self.fonts = fonts;
        self.texture_slots = next_slots;
        // Initial load can also replace metadata preloaded by a plugin.
        self.sync_live_texture_slots();
        Ok(())
    }

    /// Atlas assets.
    pub fn atlas_assets(&self) -> impl Iterator<Item = &AtlasAsset> {
        runtime_assets::active_first(&self.atlases)
    }

    /// Font assets.
    pub fn font_assets(&self) -> impl Iterator<Item = &FontAsset> {
        runtime_assets::active_first(&self.fonts)
    }

    /// Asset source.
    pub fn asset_source(&self) -> Option<&Arc<dyn AssetSource>> {
        self.asset_source.as_ref()
    }

    fn ingest_live_touches(&mut self) {
        for event in self.pending_touches.drain(..) {
            self.tick_touches.push(event);
        }
    }

    fn apply_input(&mut self, tick: u64) {
        // Take the vector rather than cloning it; its allocation is returned to
        // the map immediately, so replaying a tick performs no heap allocation.
        let mut events = match self.input.get_mut(&tick) {
            Some(events) => std::mem::take(events),
            None => return,
        };
        for event in events.drain(..) {
            self.tick_touches.push(TouchEvent {
                pointer_id: event.pointer_id,
                x: event.x,
                y: event.y,
                phase: event.phase,
                // A replay script has no wall clock: the tick *is* the time
                // unless the script names an explicit sub-tick offset.
                timestamp_us: event
                    .timestamp_us
                    .unwrap_or(event.tick.saturating_mul(1_000_000) / 60),
            });
            // A compiled plugin drives transforms from the typed event above.
            // Teleporting the named entity too would bypass smoothing/clamps.
            if self.has_fixed_systems() || self.world_dt() == 0. {
                continue;
            }
            let target = match event.target {
                Some(id) => Some(StableId(id)),
                None => self.find_named("player"),
            };
            let Some(id) = target else { continue };
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
                transform.x = event.x;
                transform.y = event.y;
            }
        }
        if let Some(slot) = self.input.get_mut(&tick) {
            *slot = events;
        }
    }

    fn demo_motion_tick(&mut self) {
        self.id_scratch.clear();
        self.id_scratch.extend(self.world.ids());
        let time = self.time_control.world_ticks() as f32 * mp_core::FIXED_TIMESTEP_SECS as f32;
        let scale = self.world_dt() / mp_core::FIXED_TIMESTEP_SECS as f32;
        for index in 0..self.id_scratch.len() {
            let id = self.id_scratch[index];
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            let jitter = (self.rng.next_f32() - 0.5) * 0.04;
            if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
                transform.rot += jitter * scale;
                transform.y += mp_core::sinf(time * 0.9 + index as f32 * 0.7) * 0.35 * scale;
            }
        }
    }

    /// Current [`GamePhase`] lifecycle state (excluded from canonical state hash).
    pub fn phase(&self) -> GamePhase {
        self.phase.current
    }

    /// Previous [`GamePhase`] before the most recent transition.
    pub fn previous_phase(&self) -> GamePhase {
        self.phase.previous
    }

    /// Number of [`Self::step`] calls elapsed in the current [`GamePhase`].
    pub fn ticks_in_phase(&self) -> u64 {
        self.phase.ticks_in_phase
    }

    /// Transition to `next` phase. Returns `false` if already in `next`.
    pub fn set_phase(&mut self, next: GamePhase) -> bool {
        self.phase.set(next)
    }

    /// Return `true` when the app is currently in [`GamePhase::Play`].
    pub fn is_playing(&self) -> bool {
        self.phase.is_playing()
    }

    /// Serialise every registered component, sorted by `StableId`.
    pub fn snapshot(&self) -> Snapshot {
        let mut entities = Vec::with_capacity(self.world.len());
        for id in self.world.ids() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            entities.push(SnapshotEntity {
                id: id.raw(),
                name: self.names.get(&id).cloned().flatten(),
                components: self.registry.snapshot_entity(self.world.world(), entity),
            });
        }
        let script_state = self
            .runtime_hook
            .as_deref()
            .and_then(RuntimeHook::snapshot_state);
        let state_hash = canonical_state_hash(
            self.tick,
            self.time_seconds(),
            &entities,
            script_state.as_ref(),
        );
        let resources = self.snapshot_serialized_resources();
        Snapshot {
            schema: SNAPSHOT_SCHEMA_URL,
            tick: self.tick,
            time_seconds: self.time_seconds(),
            state_hash,
            entities,
            script_state,
            resources,
        }
    }

    /// Canonical state string.
    pub fn canonical_state_string(&self) -> String {
        let snapshot = self.snapshot();
        let value = canonical_state_value(
            snapshot.tick,
            snapshot.time_seconds,
            &snapshot.entities,
            snapshot.script_state.as_ref(),
        );
        serde_json::to_string(&value).expect("canonical state is serialisable")
    }

    /// Serialize state JSON for `--dump-state`, optionally omitting hidden entities.
    ///
    /// Includes the `Visible` component value when present on an entity without
    /// altering [`Self::snapshot`] or the locked canonical `state_hash`.
    pub fn dump_state_string(&self, visible_only: bool) -> String {
        let mut snapshot = self.snapshot();
        let mut entities = Vec::with_capacity(snapshot.entities.len());
        for mut entity in snapshot.entities.drain(..) {
            let id = StableId(entity.id);
            let is_vis = self.is_visible(id);
            if visible_only && !is_vis {
                continue;
            }
            if let Ok(vis) = self.world.get::<&mp_schema::Visible>(id) {
                entity
                    .components
                    .entry("Visible".to_owned())
                    .or_insert_with(|| Value::Bool(vis.0));
            }
            entities.push(entity);
        }
        let mut value = canonical_state_value(
            snapshot.tick,
            snapshot.time_seconds,
            &entities,
            snapshot.script_state.as_ref(),
        );
        if !snapshot.resources.is_empty()
            && let Value::Object(ref mut map) = value
        {
            map.insert(
                "resources".to_owned(),
                serde_json::to_value(&snapshot.resources).expect("resources are serialisable"),
            );
        }
        serde_json::to_string(&value).expect("dump state is serialisable")
    }

    /// Convenience allocating form of [`GameApp::quads_into`].
    pub fn quads(&self) -> Vec<QuadInstance> {
        let mut quads = Vec::new();
        self.quads_into(&mut quads);
        quads
    }

    /// Reserve reusable quad capacity outside the measured hot loop.
    pub fn reserve_quad_capacity(&self, out: &mut Vec<QuadInstance>, additional: usize) {
        out.reserve(additional);
    }

    /// Clear and refill a caller-owned vector with all four quad modes.
    /// With sufficient capacity this performs no heap allocation.
    pub fn quads_into(&self, out: &mut Vec<QuadInstance>) {
        out.clear();
        self.scene_manager.emit_backgrounds(out);
        self.entity_quads_into(out);
        let canvas = [
            self.scene.canvas.width.max(1) as f32,
            self.scene.canvas.height.max(1) as f32,
        ];
        self.fx
            .emit_quads_into(&self.world, &self.atlases, canvas, out);
    }

    /// Append only scene entities, excluding transient particles and FX.
    fn entity_quads_into(&self, out: &mut Vec<QuadInstance>) {
        for id in self.world.ids() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            let shape = self.world.world().get::<&ShapeSdf>(entity).ok();
            let sprite = self.world.world().get::<&SpriteRenderer>(entity).ok();
            let nine = self.world.world().get::<&NineSlice>(entity).ok();
            let text = self.world.world().get::<&TextMsdf>(entity).ok();
            let tm = self.world.world().get::<&Tilemap>(entity).ok();
            let drawable = shape.is_some()
                || sprite.is_some()
                || nine.is_some()
                || text.is_some()
                || tm.is_some();
            if !drawable {
                continue;
            }
            let Some(transform) = self.world_transform(id) else {
                continue;
            };
            if !transform.scale_x.is_finite()
                || !transform.scale_y.is_finite()
                || transform.scale_x == 0.0
                || transform.scale_y == 0.0
            {
                continue;
            }
            if self
                .world
                .world()
                .get::<&mp_schema::Visible>(entity)
                .is_ok_and(|v| !v.0)
            {
                continue;
            }
            let screen_space = self.world.world().get::<&ScreenSpace>(entity).is_ok();
            let first = out.len();
            if let Some(shape) = shape
                && (shape.fill[3] > 0.0 || (shape.border_width > 0.0 && shape.border[3] > 0.0))
            {
                out.push(shape_quad(&transform, &shape));
            }
            if let Some(sprite) = sprite
                && sprite.color[3] > 0.0
                && let Some(atlas) = self.atlases.get(&sprite.atlas)
                && let Some(uv) = frame_uv(&atlas.meta, &sprite.frame)
                && let Some(frame) = atlas.meta.frames.get(&sprite.frame)
            {
                let opts = self
                    .world
                    .world()
                    .get::<&mp_schema::SpriteOptions>(entity)
                    .ok();
                let additive = opts.as_deref().is_some_and(|o| o.additive);
                let depth_hint = opts.as_deref().map_or(0, |o| o.depth_hint);
                let flash_color = opts.as_deref().map_or([0.0; 4], |o| o.flash_color);
                push_sprite_quad(
                    out,
                    frame,
                    &transform,
                    uv,
                    linear_rgba(sprite.color),
                    atlas.texture_slot_id,
                    sprite.z_layer,
                    additive,
                    depth_hint,
                    flash_color,
                );
            }
            if let Some(nine) = nine
                && nine.color[3] > 0.0
                && let Some(atlas) = self.atlases.get(&nine.atlas)
                && let (Some(uv), Some(insets), Some(frame)) = (
                    frame_uv(&atlas.meta, &nine.frame),
                    nine_slice_insets(&atlas.meta, &nine.frame, nine.border),
                    atlas.meta.frames.get(&nine.frame),
                )
            {
                out.push(QuadInstance::nine_slice(
                    [transform.x, transform.y],
                    [
                        frame.w as f32 * transform.scale_x.abs(),
                        frame.h as f32 * transform.scale_y.abs(),
                    ],
                    transform.rot,
                    uv,
                    insets,
                    nine.border,
                    linear_rgba(nine.color),
                    atlas.texture_slot_id,
                    nine.z_layer,
                ));
            }
            if let Some(text) = text
                && text.color[3] > 0.0
                && !text.text.is_empty()
                && let Some(font) = self.fonts.get(&text.font)
            {
                let first = out.len();
                layout_text_into(
                    &font.meta,
                    font.texture_slot_id,
                    &text.text,
                    [transform.x, transform.y],
                    text.size,
                    linear_rgba(text.color),
                    text.z_layer,
                    text.max_width,
                    text.align,
                    out,
                );
                if transform.rot != 0. || transform.scale_x != 1. || transform.scale_y != 1. {
                    let (sin, cos) = mp_core::sin_cos_rad(transform.rot);
                    for quad in &mut out[first..] {
                        let m = &mut quad.model_matrix;
                        for column in 0..4 {
                            let i = column * 4;
                            let x = (m[i] - if column == 3 { transform.x } else { 0. })
                                * transform.scale_x;
                            let y = (m[i + 1] - if column == 3 { transform.y } else { 0. })
                                * transform.scale_y;
                            m[i] = cos * x - sin * y + if column == 3 { transform.x } else { 0. };
                            m[i + 1] =
                                sin * x + cos * y + if column == 3 { transform.y } else { 0. };
                        }
                    }
                }
            }
            if let Some(tm) = tm {
                let atlas_pair = tm
                    .atlas
                    .as_deref()
                    .and_then(|name| self.atlases.get(name))
                    .map(|a| (&a.meta, a.texture_slot_id));
                let bounds = if screen_space {
                    let (w, h) = self.canvas_size();
                    Some([0.0, 0.0, w as f32, h as f32])
                } else {
                    let cam = self.camera_view();
                    if cam.rotation_rad == 0.0 && cam.zoom.is_finite() && cam.zoom > 0.0 {
                        let (w, h) = self.canvas_size();
                        let hw = (w as f32 * 0.5) / cam.zoom;
                        let hh = (h as f32 * 0.5) / cam.zoom;
                        Some([cam.x - hw, cam.y - hh, cam.x + hw, cam.y + hh])
                    } else {
                        None
                    }
                };
                emit_tilemap_quads(
                    &tm,
                    [transform.x, transform.y],
                    [transform.scale_x, transform.scale_y],
                    atlas_pair,
                    bounds,
                    out,
                );
            }
            if screen_space {
                for quad in &mut out[first..] {
                    quad.set_screen_space(true);
                }
            }
        }
    }

    /// Append the active scene's full frame (entities, effects and styled HUD)
    /// without already-stacked backgrounds. Used to freeze a base frame under
    /// an additive overlay.
    pub(crate) fn render_quads_into(&self, out: &mut Vec<QuadInstance>) {
        self.entity_quads_into(out);
        let canvas = [
            self.scene.canvas.width.max(1) as f32,
            self.scene.canvas.height.max(1) as f32,
        ];
        self.fx
            .emit_quads_into(&self.world, &self.atlases, canvas, out);
        self.ui_quads_into(out);
    }

    fn ui_quads_into(&self, out: &mut Vec<QuadInstance>) {
        let Some(mut tree) = crate::ui::ui_tree_for(self) else {
            return;
        };
        let (w, h) = self.canvas_size();
        let canvas = [w as f32, h as f32];
        tree.update(canvas, self.safe_area());
        tree.update_world_pins(self);
        let (theme, font) = crate::ui::ui_style_for(self);
        let mut batch = QuadBatch::with_capacity(256);
        crate::ui::emit_middle(
            &tree,
            &theme,
            font,
            canvas,
            crate::ui::UiPass::Base,
            &mut batch,
        );
        out.extend_from_slice(batch.instances());
        for pass in crate::ui::middle_passes(&tree) {
            batch.clear();
            crate::ui::emit_middle(&tree, &theme, font, canvas, pass, &mut batch);
            let first = out.len();
            out.extend_from_slice(batch.instances());
            if let crate::ui::UiPass::Scroll(id) = pass {
                let clip = tree
                    .scroll_clip(id)
                    .map(|r| [r.x, r.y, r.width, r.height])
                    .unwrap_or([0.0; 4]);
                for quad in &mut out[first..] {
                    quad.set_clip_rect(Some(clip));
                }
            }
        }
        batch.clear();
        crate::ui::emit_top(&tree, &theme, font, canvas, self.safe_area(), &mut batch);
        out.extend_from_slice(batch.instances());
    }

    /// Camera view.
    pub fn camera_view(&self) -> CameraView {
        let (w, h) = self.canvas_size();
        self.camera_rig.view([w as f32, h as f32])
    }

    fn step_camera(&mut self) {
        let target = match self.camera_rig.follow() {
            Some(CameraFollow::Point(p)) => Some(p),
            Some(CameraFollow::Entity(id)) => self.world_transform(id).map(|t| [t.x, t.y]),
            None => None,
        };
        let (w, h) = self.canvas_size();
        self.camera_rig.step(target, [w as f32, h as f32]);
    }

    /// Canvas size.
    pub fn canvas_size(&self) -> (u32, u32) {
        (
            self.scene.canvas.width.max(1),
            self.scene.canvas.height.max(1),
        )
    }

    /// Clear color.
    pub fn clear_color(&self) -> Color {
        let [r, g, b, a] = self.scene.canvas.background;
        Color::new(r, g, b, a)
    }

    /// Clear color linear.
    pub fn clear_color_linear(&self) -> [f32; 4] {
        self.clear_color().to_linear()
    }

    /// Background srgb8.
    pub fn background_srgb8(&self) -> [u8; 4] {
        self.clear_color().to_srgb8()
    }

    /// Return the tile under `world_pos` for entity `id`'s [`Tilemap`].
    pub fn tilemap_at(&self, id: StableId, world_pos: [f32; 2]) -> Option<tilemap::TileHit> {
        let entity = self.world.entity(id)?;
        let tm = self.world.world().get::<&Tilemap>(entity).ok()?;
        let tr = self.world_transform(id)?;
        tilemap::tile_at(&tm, &tr, world_pos)
    }

    /// True if `world_pos` falls inside a solid tile of entity `id`'s [`Tilemap`].
    pub fn tilemap_is_solid(&self, id: StableId, world_pos: [f32; 2]) -> bool {
        self.tilemap_at(id, world_pos).is_some_and(|h| h.solid)
    }

    /// Query tiles overlapping `aabb` for entity `id`'s [`Tilemap`].
    pub fn tilemap_query_aabb(
        &self,
        id: StableId,
        aabb: mp_core::Aabb2d,
        solid_only: bool,
        out: &mut Vec<tilemap::TileHit>,
    ) -> usize {
        let Some(entity) = self.world.entity(id) else {
            return 0;
        };
        let Ok(tm) = self.world.world().get::<&Tilemap>(entity) else {
            return 0;
        };
        let Some(tr) = self.world_transform(id) else {
            return 0;
        };
        tilemap::query_aabb(&tm, &tr, aabb, solid_only, out)
    }

    /// Cast a ray against solid tiles in entity `id`'s [`Tilemap`].
    pub fn tilemap_raycast(
        &self,
        id: StableId,
        ray: mp_core::Ray2d,
        max_distance: f32,
    ) -> Option<tilemap::TileRayHit> {
        let entity = self.world.entity(id)?;
        let tm = self.world.world().get::<&Tilemap>(entity).ok()?;
        let tr = self.world_transform(id)?;
        tilemap::raycast_solid(&tm, &tr, ray, max_distance)
    }

    /// Slide `aabb` by `delta` against solid tiles in entity `id`'s [`Tilemap`].
    pub fn tilemap_resolve_aabb_move(
        &self,
        id: StableId,
        aabb: mp_core::Aabb2d,
        delta: [f32; 2],
    ) -> ([f32; 2], [bool; 2]) {
        let Some(entity) = self.world.entity(id) else {
            return ([0.0, 0.0], [false, false]);
        };
        let Ok(tm) = self.world.world().get::<&Tilemap>(entity) else {
            return ([0.0, 0.0], [false, false]);
        };
        let Some(tr) = self.world_transform(id) else {
            return ([0.0, 0.0], [false, false]);
        };
        tilemap::resolve_aabb_move(&tm, &tr, aabb, delta)
    }

    /// Unique `Material2d.shader` paths referenced by live entities, in sorted order.
    pub fn material_shader_refs(&self) -> Vec<String> {
        let mut refs = std::collections::BTreeSet::new();
        for mat in self.world.world().query::<&mp_schema::Material2d>().iter() {
            if !mat.shader.trim().is_empty() {
                refs.insert(mat.shader.clone());
            }
        }
        refs.into_iter().collect()
    }

    /// Read the [`mp_schema::Material2d`] attached to `id`, if any.
    pub fn entity_material(&self, id: StableId) -> Option<mp_schema::Material2d> {
        let entity = self.world.entity(id)?;
        let mat = self
            .world
            .world()
            .get::<&mp_schema::Material2d>(entity)
            .ok()?;
        Some((*mat).clone())
    }

    /// Update the 64-byte `params` array of entity `id`'s [`mp_schema::Material2d`].
    pub fn set_material_params(&mut self, id: StableId, params: [f32; 16]) -> bool {
        let Some(entity) = self.world.entity(id) else {
            return false;
        };
        if !params.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Ok(mut mat) = self.world.world().get::<&mut mp_schema::Material2d>(entity) else {
            return false;
        };
        mat.params = params;
        true
    }

    /// Live-preview convenience pointer movement, outside deterministic replay.
    pub fn apply_pointer(&mut self, x: f32, y: f32) {
        let (w, h) = self.canvas_size();
        let [x, y] = self
            .camera_rig
            .screen_to_world([x, y], [w as f32, h as f32]);
        let target = self.find_named("player").or_else(|| {
            self.world.ids().find(|id| {
                self.world
                    .entity(*id)
                    .is_some_and(|entity| self.world.world().get::<&ShapeSdf>(entity).is_ok())
            })
        });
        let Some(entity) = target.and_then(|id| self.world.entity(id)) else {
            return;
        };
        if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
            transform.x = x;
            transform.y = y;
        }
    }
}

fn sync_component<T>(world: &mut MpWorld, entity: Entity, value: &Option<T>)
where
    T: Clone + Send + Sync + 'static,
{
    match value {
        Some(value) => {
            if let Ok(mut current) = world.world_mut().get::<&mut T>(entity) {
                *current = value.clone();
            } else {
                let _ = world.world_mut().insert_one(entity, value.clone());
            }
        }
        None => {
            let _ = world.world_mut().remove_one::<T>(entity);
        }
    }
}

fn check_hierarchy(scene: &Scene) -> Result<(), BuildError> {
    mp_schema::validate_hierarchy(scene).map_err(|report| {
        if let Some(error) = report.errors.first() {
            BuildError::InvalidHierarchy(format!("{}: {}", error.code, error.message))
        } else {
            BuildError::InvalidHierarchy("invalid hierarchy".to_owned())
        }
    })
}

type AssetMaps = (BTreeMap<String, AtlasAsset>, BTreeMap<String, FontAsset>);

fn build_ui_widget_ids(names: &[Option<String>]) -> BTreeMap<String, u16> {
    let mut map = BTreeMap::new();
    for (idx, name) in names.iter().enumerate() {
        if let Some(name) = name
            && let Ok(slot) = u16::try_from(idx)
        {
            map.entry(name.clone()).or_insert(slot);
        }
    }
    map
}

fn collect_ui_widget_names(scene: &Scene) -> Vec<Option<String>> {
    fn visit(def: &WidgetDef, out: &mut Vec<Option<String>>) {
        if out.len() >= ui::MAX_WIDGETS {
            return;
        }
        match def {
            WidgetDef::Stack(s) => {
                if s.fill.is_some() {
                    out.push(s.name.clone());
                }
                for child in &s.children {
                    visit(child, out);
                }
            }
            WidgetDef::GridLayout(g) => {
                if g.fill.is_some() {
                    out.push(g.name.clone());
                }
                for child in &g.children {
                    visit(child, out);
                }
            }
            WidgetDef::Scroll(s) => {
                out.push(s.name.clone());
                for child in &s.children {
                    visit(child, out);
                }
            }
            WidgetDef::Modal(m) => {
                out.push(m.name.clone());
                for child in &m.children {
                    visit(child, out);
                }
            }
            WidgetDef::Button(d) => out.push(d.name.clone()),
            WidgetDef::Toggle(d) => out.push(d.name.clone()),
            WidgetDef::Slider(d) => out.push(d.name.clone()),
            WidgetDef::Image(d) => out.push(d.name.clone()),
            WidgetDef::ProgressBar(d) | WidgetDef::Gauge(d) => out.push(d.name.clone()),
            WidgetDef::Badge(d) => out.push(d.name.clone()),
            WidgetDef::RadialDial(d) => out.push(d.name.clone()),
            WidgetDef::Text(_) => {}
        }
    }

    let mut names = Vec::new();
    if let Some(ui_doc) = &scene.ui {
        visit(&ui_doc.root, &mut names);
    }
    names
}

/// Collect the atlas references named by `Image` widgets so a UI-only atlas
/// still loads. Sprites without an explicit `atlas` are skipped: they resolve
/// against whatever atlas another consumer already loaded.
fn collect_ui_atlas_refs(def: &WidgetDef, out: &mut BTreeSet<String>) {
    match def {
        WidgetDef::Image(image) => {
            if let Some(atlas) = &image.atlas {
                out.insert(atlas.clone());
            }
        }
        WidgetDef::Stack(stack) => {
            for child in &stack.children {
                collect_ui_atlas_refs(child, out);
            }
        }
        WidgetDef::Scroll(scroll) => {
            for child in &scroll.children {
                collect_ui_atlas_refs(child, out);
            }
        }
        WidgetDef::Modal(modal) => {
            for child in &modal.children {
                collect_ui_atlas_refs(child, out);
            }
        }
        WidgetDef::GridLayout(grid) => {
            for child in &grid.children {
                collect_ui_atlas_refs(child, out);
            }
        }
        WidgetDef::Text(_)
        | WidgetDef::Button(_)
        | WidgetDef::Toggle(_)
        | WidgetDef::Slider(_)
        | WidgetDef::ProgressBar(_)
        | WidgetDef::Gauge(_)
        | WidgetDef::Badge(_)
        | WidgetDef::RadialDial(_) => {}
    }
}

fn load_asset_metadata(
    scene: &Scene,
    root: &Path,
    base: &Path,
    source: &dyn AssetSource,
    previous: (&BTreeMap<String, AtlasAsset>, &BTreeMap<String, FontAsset>),
    slots: &mut runtime_assets::TextureSlotAllocator,
) -> Result<AssetMaps, BuildError> {
    let (previous_atlases, previous_fonts) = previous;
    let mut atlas_refs = BTreeSet::new();
    let mut font_refs = BTreeSet::new();
    for entity in &scene.root_entities {
        if let Some(sprite) = &entity.components.sprite_renderer {
            atlas_refs.insert(sprite.atlas.clone());
        }
        if let Some(nine) = &entity.components.nine_slice {
            atlas_refs.insert(nine.atlas.clone());
        }
        if let Some(text) = &entity.components.text_msdf {
            font_refs.insert(text.font.clone());
        }
        if let Some(tm) = &entity.components.tilemap
            && let Some(atlas) = &tm.atlas
        {
            atlas_refs.insert(atlas.clone());
        }
    }
    // A UI `Image` may be the only consumer of an atlas, and `ui.theme.font`
    // may be the only font reference in a UI-only scene.
    if let Some(ui) = &scene.ui {
        collect_ui_atlas_refs(&ui.root, &mut atlas_refs);
        if let Some(font) = ui
            .theme
            .as_ref()
            .and_then(|theme| theme.font.as_deref())
            .filter(|name| !name.is_empty())
        {
            font_refs.insert(font.to_owned());
        }
    }

    // Frozen quads still need their original metadata and slots. Only reload
    // active references, reserving all old ids until the preparation succeeds.
    let mut atlases = runtime_assets::background_assets(previous_atlases);
    for reference in atlas_refs {
        runtime_assets::check_active_reference(&reference)?;
        let texture_slot_id = match previous_atlases.get(&reference) {
            Some(asset) => slots.refresh(asset.texture_slot_id),
            None => slots.allocate()?,
        };
        let meta_path = resolve_reference(root, base, &reference)?;
        let meta: AtlasMeta = read_json(source, &meta_path)?;
        let image_path = resolve_reference(
            root,
            meta_path.parent().unwrap_or_else(|| Path::new(".")),
            &meta.image,
        )?;
        atlases.insert(
            reference.clone(),
            AtlasAsset {
                reference,
                meta_path,
                image_path,
                meta,
                texture_slot_id,
            },
        );
    }
    let mut fonts = runtime_assets::background_assets(previous_fonts);
    for reference in font_refs {
        runtime_assets::check_active_reference(&reference)?;
        let texture_slot_id = match previous_fonts.get(&reference) {
            Some(asset) => slots.refresh(asset.texture_slot_id),
            None => slots.allocate()?,
        };
        let meta_path = resolve_reference(root, base, &reference)?;
        let meta: MsdfFontMeta = read_json(source, &meta_path)?;
        let image_path = resolve_reference(
            root,
            meta_path.parent().unwrap_or_else(|| Path::new(".")),
            &meta.image,
        )?;
        fonts.insert(
            reference.clone(),
            FontAsset {
                reference,
                meta_path,
                image_path,
                meta,
                texture_slot_id,
            },
        );
    }
    Ok((atlases, fonts))
}

/// Resolve a scene reference strictly inside the project root.
///
/// The result is root-relative, which is exactly what
/// [`AssetSource::read_bytes`] expects, so a scene can never read a file that
/// lives outside its project (absolute paths, `..` above the root, or a symlink
/// pointing out of it are rejected before any I/O happens).
fn resolve_reference(root: &Path, base: &Path, reference: &str) -> Result<PathBuf, BuildError> {
    mp_platform::assets::resolve_within(root, base, reference)
        .map_err(|error| BuildError::Asset(format!("asset reference `{reference}`: {error}")))
}

fn read_json<T: DeserializeOwned>(source: &dyn AssetSource, path: &Path) -> Result<T, BuildError> {
    let text = source.read_string(path).map_err(|error| {
        BuildError::Asset(format!("could not read {}: {error}", path.display()))
    })?;
    serde_json::from_str(&text)
        .map_err(|error| BuildError::Asset(format!("{}: {error}", path.display())))
}

/// Centre and full destination size for an atlas frame.
///
/// A trimmed frame keeps its **trimmed** size: the UV rect addresses only the
/// kept pixels, so stretching it to `source_w × source_h` would squash the
/// sprite. Instead the quad is shifted to where the untrimmed sprite would have
/// drawn that rectangle, because the baker packs the trimmed pixels and records
/// the removed columns/rows (`trim_x`, `trim_y`).
///
/// Canvas `+y` points down (the vertex shader flips NDC), so a row removed from
/// the top shifts the centre up by that row count. Frames without the full trim
/// quartet return the transform origin unchanged, keeping every existing scene
/// and its locked determinism hash byte-identical.
pub fn frame_placement(frame: &AtlasFrame, transform: &Transform) -> ([f32; 2], [f32; 2]) {
    let size = [
        frame.w as f32 * transform.scale_x.abs(),
        frame.h as f32 * transform.scale_y.abs(),
    ];
    let (Some(source_w), Some(source_h), Some(trim_x), Some(trim_y)) =
        (frame.source_w, frame.source_h, frame.trim_x, frame.trim_y)
    else {
        return ([transform.x, transform.y], size);
    };
    let dx = (trim_x as f32 + frame.w as f32 * 0.5 - source_w as f32 * 0.5) * transform.scale_x;
    let dy = (trim_y as f32 + frame.h as f32 * 0.5 - source_h as f32 * 0.5) * transform.scale_y;
    let (sin, cos) = mp_core::sin_cos_rad(transform.rot);
    (
        [
            transform.x + dx * cos - dy * sin,
            transform.y + dx * sin + dy * cos,
        ],
        size,
    )
}

/// Append the sprite quad for `frame`, honouring trim placement, blend mode, and `depth_hint`.
#[allow(clippy::too_many_arguments)]
fn push_sprite_quad(
    out: &mut Vec<QuadInstance>,
    frame: &AtlasFrame,
    transform: &Transform,
    uv: [f32; 4],
    color: [f32; 4],
    texture_slot_id: u32,
    z_layer: f32,
    additive: bool,
    depth_hint: i32,
    flash_color: [f32; 4],
) {
    let (center, size) = frame_placement(frame, transform);
    let [u0, v0, u1, v1] = uv;
    let uv = [
        if transform.scale_x < 0.0 { u1 } else { u0 },
        if transform.scale_y < 0.0 { v1 } else { v0 },
        if transform.scale_x < 0.0 { u0 } else { u1 },
        if transform.scale_y < 0.0 { v0 } else { v1 },
    ];
    let mut quad = QuadInstance::sprite(
        center,
        size,
        transform.rot,
        uv,
        color,
        texture_slot_id,
        z_layer,
    );
    if additive {
        quad.set_blend_mode(mp_render_2d::BlendMode2D::Additive);
    }
    if depth_hint != 0 {
        quad.set_depth_hint(depth_hint);
    }
    if flash_color[3] != 0.0 {
        quad.set_flash_color(flash_color);
    }
    out.push(quad);
}

fn shape_quad(transform: &Transform, shape: &ShapeSdf) -> QuadInstance {
    let half_w = (shape.size[0] * transform.scale_x.abs() * 0.5).max(0.0);
    let half_h = (shape.size[1] * transform.scale_y.abs() * 0.5).max(0.0);
    let radius = match shape.shape {
        ShapeKind::Circle => half_w.min(half_h),
        ShapeKind::RoundedRect | ShapeKind::Hexagon => shape.corner_radius.min(half_w.min(half_h)),
        ShapeKind::Ellipse => 0.0,
    };
    let mut quad = if shape.shadow_strength > 0.0 {
        QuadInstance::sdf_shadowed(
            [transform.x, transform.y],
            [half_w, half_h],
            transform.rot,
            radius,
            linear_rgba(shape.fill),
            linear_rgba(shape.border),
            shape.border_width.max(0.0),
            shape.shadow_feather.max(0.0),
            shape.shadow_offset,
            shape.shadow_strength,
            shape.z_layer,
        )
    } else {
        QuadInstance::sdf_with_layer(
            [transform.x, transform.y],
            [half_w, half_h],
            transform.rot,
            radius,
            linear_rgba(shape.fill),
            linear_rgba(shape.border),
            shape.border_width.max(0.0),
            shape.z_layer,
        )
    };
    if shape.shape == ShapeKind::Ellipse {
        quad.set_sdf_shape(mp_render_2d::QUAD_SDF_SHAPE_ELLIPSE);
    } else if shape.shape == ShapeKind::Hexagon {
        quad.set_sdf_shape(mp_render_2d::QUAD_SDF_SHAPE_HEXAGON);
    }
    if let Some(rect) = shape.clip_rect {
        quad.set_clip_rect(Some(rect));
    }
    quad
}

fn linear_rgba(srgb: [f32; 4]) -> [f32; 4] {
    Color::new(srgb[0], srgb[1], srgb[2], srgb[3]).to_linear()
}

fn canonical_state_value(
    tick: u64,
    time_seconds: f64,
    entities: &[SnapshotEntity],
    script_state: Option<&Value>,
) -> Value {
    let mut root = serde_json::Map::new();
    root.insert("tick".to_owned(), Value::from(tick));
    root.insert("time_seconds".to_owned(), Value::from(time_seconds));
    root.insert(
        "entities".to_owned(),
        serde_json::to_value(entities).expect("entities are serialisable"),
    );
    if let Some(script_state) = script_state {
        root.insert("script_state".to_owned(), script_state.clone());
    }
    let mut value = Value::Object(root);
    canonicalize(&mut value);
    value
}

fn canonical_state_hash(
    tick: u64,
    time_seconds: f64,
    entities: &[SnapshotEntity],
    script_state: Option<&Value>,
) -> String {
    let value = canonical_state_value(tick, time_seconds, entities, script_state);
    let bytes = serde_json::to_vec(&value).expect("canonical state is serialisable");
    format!("{:016x}", fnv1a64(&bytes))
}

fn canonicalize(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if number.is_f64()
                && let Some(float) = number.as_f64()
                && float == 0.0
            {
                *number = serde_json::Number::from_f64(0.0).expect("zero is finite");
            }
        }
        Value::Array(items) => {
            for item in items {
                canonicalize(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                canonicalize(item);
            }
        }
        _ => {}
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::{Canvas, Components, ShapeKind, TransitionDef, TransitionKindName};

    fn scene() -> Scene {
        Scene {
            version: 1,
            name: "test".into(),
            demo_motion: true,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
            canvas: Canvas {
                width: 1080,
                height: 2400,
                background: [0.0, 0.0, 0.0, 1.0],
            },
            root_entities: vec![EntityDef {
                id: None,
                name: Some("card".into()),
                components: Components {
                    transform: Some(Transform {
                        x: 540.0,
                        y: 1200.0,
                        ..Transform::default()
                    }),
                    camera_2d: None,
                    shape_sdf: Some(ShapeSdf {
                        z_layer: 0.0,
                        shape: ShapeKind::RoundedRect,
                        size: [800.0, 500.0],
                        corner_radius: 64.0,
                        fill: [0.2, 0.6, 0.9, 1.0],
                        border: [1.0, 1.0, 1.0, 1.0],
                        border_width: 8.0,
                        shadow_feather: 0.0,
                        shadow_offset: [0.0, 0.0],
                        shadow_strength: 0.0,
                        clip_rect: None,
                    }),
                    ..Components::default()
                },
            }],
        }
    }

    #[test]
    fn missing_ids_are_assigned_in_order() {
        fn empty(id: Option<u64>) -> EntityDef {
            EntityDef {
                id,
                name: None,
                components: Components::default(),
            }
        }
        let entities = vec![empty(Some(2)), empty(None), empty(None)];
        assert_eq!(assign_ids(&entities), vec![2, 1, 3]);
    }

    #[test]
    fn same_seed_same_hash() {
        let mut a = GameApp::from_scene(scene(), 42).unwrap();
        let mut b = GameApp::from_scene(scene(), 42).unwrap();
        a.run_ticks(600);
        b.run_ticks(600);
        assert_eq!(a.snapshot().state_hash, b.snapshot().state_hash);
        assert_eq!(a.canonical_state_string(), b.canonical_state_string());
    }

    #[test]
    fn different_seed_changes_hash() {
        let mut a = GameApp::from_scene(scene(), 42).unwrap();
        let mut b = GameApp::from_scene(scene(), 43).unwrap();
        a.run_ticks(120);
        b.run_ticks(120);
        assert_ne!(a.snapshot().state_hash, b.snapshot().state_hash);
    }

    #[test]
    fn snapshot_has_sorted_entities_and_components() {
        let app = GameApp::from_scene(scene(), 1).unwrap();
        let snapshot = app.snapshot();
        assert_eq!(snapshot.entities.len(), 1);
        let components = &snapshot.entities[0].components;
        assert!(components.contains_key("ShapeSdf"));
        assert!(components.contains_key("Transform"));
        assert_eq!(components.keys().cloned().collect::<Vec<_>>(), {
            let mut keys: Vec<_> = components.keys().cloned().collect();
            keys.sort();
            keys
        });
    }

    #[test]
    fn snapshot_reads_back_from_its_own_json() {
        let app = GameApp::from_scene(scene(), 1).unwrap();
        let snapshot = app.snapshot();
        let text = serde_json::to_string(&snapshot).unwrap();
        let round_trip: Snapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(round_trip.tick, snapshot.tick);
        assert_eq!(round_trip.state_hash, snapshot.state_hash);
        assert_eq!(round_trip.entities.len(), snapshot.entities.len());
        assert_eq!(round_trip.schema, SNAPSHOT_SCHEMA_URL);

        // `$schema` is advisory: a hand-written state without it still reads.
        let bare = r#"{"tick":5,"time_seconds":0.5,"state_hash":"x","entities":[]}"#;
        let parsed: Snapshot = serde_json::from_str(bare).unwrap();
        assert_eq!(parsed.schema, SNAPSHOT_SCHEMA_URL);
        assert_eq!(parsed.tick, 5);
    }

    #[test]
    fn quads_match_shapes() {
        let app = GameApp::from_scene(scene(), 1).unwrap();
        let quads = app.quads();
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].flags[0], QUAD_FLAG_SDF);
        assert_eq!(quads[0].uv_min_max[0], 400.0);
        assert_eq!(quads[0].uv_min_max[1], 250.0);
    }

    #[test]
    fn self_registering_fixed_system_runs_once_per_tick() {
        fn add(a: &mut GameApp) {
            if a.fixed_systems[&FixedStage::Update].len() < 5 {
                a.add_fixed_system(FixedStage::Update, add);
            }
        }
        let mut a = GameApp::from_scene(scene(), 1).unwrap();
        a.add_fixed_system(FixedStage::Update, add);
        a.step();
        assert_eq!(a.fixed_systems[&FixedStage::Update].len(), 2);
    }
    #[test]
    fn later_stage_registration_waits_until_next_tick() {
        let mut a = GameApp::from_scene(scene(), 1).unwrap();
        a.add_fixed_system(FixedStage::PreUpdate, |a| {
            a.add_fixed_system(FixedStage::PostUpdate, |a| a.scene.name = "ran".into())
        });
        a.step();
        assert_ne!(a.scene.name, "ran");
        a.step();
        assert_eq!(a.scene.name, "ran");
    }
    #[test]
    fn reload_scene_preserves_tick_and_updates_quads() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.run_ticks(37);
        let mut next = scene();
        next.root_entities[0]
            .components
            .shape_sdf
            .as_mut()
            .unwrap()
            .fill = [0.9, 0.1, 0.2, 1.0];
        app.reload_scene(next).unwrap();
        assert_eq!(app.tick(), 37);
        let expected = Color::new(0.9, 0.1, 0.2, 1.0).to_linear();
        assert!(app.quads().iter().any(|quad| quad.color_rgba == expected));
    }

    #[test]
    fn reload_scene_keeps_the_effect_seed() {
        // One emitter-only entity: every quad in this scene comes from the
        // particle pool, so quad equality is RNG-sequence equality.
        let scene = Scene {
            version: 1,
            name: "fx".into(),
            demo_motion: false,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: vec![mp_schema::EmitterDef {
                entity: 1,
                lifetime: 1.0,
                speed: [20.0, 60.0],
                gravity: [0.0, 0.0],
                start_size: 8.0,
                end_size: 0.0,
                start_color: [1.0, 1.0, 1.0, 1.0],
                end_color: [1.0, 1.0, 1.0, 0.0],
                rate: 0.0,
                burst: 8,
            }],
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
            canvas: Canvas {
                width: 400,
                height: 400,
                background: [0.0; 4],
            },
            root_entities: vec![mp_schema::EntityDef {
                id: Some(1),
                name: None,
                components: Components {
                    transform: Some(Transform {
                        x: 100.0,
                        y: 200.0,
                        ..Transform::default()
                    }),
                    ..Components::default()
                },
            }],
        };
        let mut clean = GameApp::from_scene(scene.clone(), 42).unwrap();
        let mut reloaded = GameApp::from_scene(scene.clone(), 42).unwrap();
        // Reload after ticking: the old bug rebuilt effects with the tick
        // number as the RNG seed instead of the construction seed.
        reloaded.run_ticks(17);
        reloaded.reload_scene(scene).unwrap();
        clean.run_ticks(1);
        reloaded.run_ticks(1);
        let clean_quads = clean.quads();
        assert!(!clean_quads.is_empty(), "the burst must emit particles");
        assert_eq!(clean_quads, reloaded.quads());
    }

    #[test]
    fn reload_scene_rejects_duplicate_ids_without_mutating() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        let before = app.canonical_state_string();
        let mut bad = scene();
        bad.root_entities[0].id = Some(1);
        let mut duplicate = bad.root_entities[0].clone();
        duplicate.id = Some(1);
        bad.root_entities.push(duplicate);
        app.host_requests.back = true;
        assert!(app.reload_scene(bad).is_err());
        assert!(app.host_requests.back);
        assert_eq!(before, app.canonical_state_string());
    }

    #[test]
    fn scene_diff_preserves_custom_components() {
        #[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
        struct CustomState(u32);

        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        let id = app.world().ids().next().unwrap();
        let entity = app.entity(id).unwrap();
        app.world_mut()
            .world_mut()
            .insert_one(entity, CustomState(77))
            .unwrap();
        let rng_before = app.rng().state();
        app.run_ticks(12);
        let rng_after = app.rng().state();
        assert_ne!(rng_before, rng_after);
        app.reload_scene(scene()).unwrap();
        assert_eq!(app.tick(), 12);
        assert_eq!(app.rng().state(), rng_after);
        assert_eq!(
            app.world().world().get::<&CustomState>(entity).unwrap().0,
            77
        );
    }

    #[test]
    fn reload_scene_clears_queued_input_and_back_request() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        let event = TouchEvent {
            pointer_id: 7,
            x: 10.,
            y: 20.,
            phase: TouchPhase::Down,
            timestamp_us: 1000,
        };
        app.push_touch_event(event);
        app.step();
        app.push_touch_event(event);
        app.host_requests.back = true;
        app.reload_scene(scene()).unwrap();
        assert!(app.touch_events().is_empty());
        assert!(!app.host_requests.back);
        app.step();
        assert!(app.touch_events().is_empty());
    }
    #[test]
    fn typed_touch_is_ingested_at_tick_boundary() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.push_touch_event(TouchEvent {
            pointer_id: 7,
            x: 10.0,
            y: 20.0,
            phase: TouchPhase::Down,
            timestamp_us: 1_000,
        });
        assert!(app.touch_events().is_empty());
        app.step();
        assert_eq!(app.touch_events().len(), 1);
        assert_eq!(app.touch_events()[0].pointer_id, 7);
    }

    #[test]
    fn replay_script_carries_pointer_id() {
        let script: InputScript =
            serde_json::from_str(r#"{"events":[{"tick":1,"x":1.0,"y":2.0,"pointer_id":5}]}"#)
                .unwrap();
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.set_input_script(script);
        app.step();
        assert_eq!(app.touch_events().len(), 1);
        assert_eq!(app.touch_events()[0].pointer_id, 5);
    }

    #[test]
    fn replay_timestamps_default_to_the_tick_and_accept_an_override() {
        let script: InputScript = serde_json::from_str(
            r#"{"events":[
                {"tick":3,"x":0.0,"y":0.0,"pointer_id":0},
                {"tick":4,"x":0.0,"y":0.0,"pointer_id":1,"timestamp_us":123}
            ]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.set_input_script(script);
        let mut seen = Vec::new();
        for _ in 0..4 {
            app.step();
            seen.extend(app.touch_events().iter().map(|event| event.timestamp_us));
        }
        // Omitted stamps stay deterministic (the tick IS the time); an explicit
        // one wins so a script can model a sub-tick delay.
        assert_eq!(seen, vec![3 * 1_000_000 / 60, 123]);
    }

    #[test]
    fn utc_date_override_drives_the_daily_seed() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.set_utc_date_override(Some((2026, 1, 1)));
        assert_eq!(app.utc_date(), (2026, 1, 1));
        assert_eq!(
            app.utc_day_index(),
            crate::calendar::days_from_civil((2026, 1, 1))
        );
        let first = app.daily_seed(7);
        app.set_utc_date_override(Some((2026, 1, 2)));
        assert_ne!(app.daily_seed(7), first, "the next day is a new seed");

        // Clearing the override returns to the live clock, never a panic.
        app.set_utc_date_override(None);
        let (year, month, day) = app.utc_date();
        assert!(year >= 1970);
        assert!((1..=12).contains(&month));
        assert!((1..=31).contains(&day));
    }

    #[test]
    fn non_finite_component_keeps_a_distinct_hash() {
        #[derive(Clone, Debug, Serialize, Deserialize)]
        struct Broken {
            value: f32,
        }

        fn app_with(value: f32) -> GameApp {
            let mut app = GameApp::from_scene(scene(), 1).unwrap();
            app.register_component::<Broken>("Broken");
            let id = app.world().ids().next().unwrap();
            let entity = app.entity(id).unwrap();
            app.world_mut()
                .world_mut()
                .insert_one(entity, Broken { value })
                .unwrap();
            app
        }

        let zero = app_with(0.0);
        let nan = app_with(f32::NAN);
        let plain = GameApp::from_scene(scene(), 1).unwrap();

        let nan_snapshot = nan.snapshot();
        let broken = nan_snapshot.entities[0]
            .components
            .get("Broken")
            .expect("non-finite component stays in the snapshot");
        assert_eq!(broken["value"], serde_json::json!({ "$non_finite": "nan" }));

        assert_ne!(nan_snapshot.state_hash, zero.snapshot().state_hash);
        assert_ne!(nan_snapshot.state_hash, plain.snapshot().state_hash);
    }

    #[test]
    fn reload_scene_preserves_custom_camera_and_resets_when_removed() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        let mut with_camera = scene();
        with_camera.root_entities.push(EntityDef {
            id: Some(99),
            name: Some("camera".into()),
            components: Components {
                transform: Some(Transform::default()),
                camera_2d: Some(Camera2D {
                    x: 100.0,
                    y: 200.0,
                    zoom: 2.5,
                    pixel_perfect: false,
                }),
                ..Components::default()
            },
        });
        app.reload_scene(with_camera).unwrap();
        assert_eq!(app.camera().x, 100.0);
        assert_eq!(app.camera().y, 200.0);
        assert_eq!(app.camera().zoom, 2.5);

        app.reload_scene(scene()).unwrap();
        assert_eq!(app.camera().x, 540.0);
        assert_eq!(app.camera().y, 1200.0);
        assert_eq!(app.camera().zoom, 1.0);
    }

    #[test]
    fn quads_into_skips_zero_scale_and_transparent_entities() {
        use mp_schema::TextAlign;

        struct MemoryAssets;
        impl AssetSource for MemoryAssets {
            fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
                let text = path.to_string_lossy();
                if text.ends_with(".atlas.json") {
                    Ok(br#"{"version":1,"image":"ui.rgba","width":64,"height":64,"frames":{"box":{"x":0,"y":0,"w":32,"h":32}}}"#.to_vec())
                } else if text.ends_with(".msdf.json") {
                    Ok(br#"{"version":1,"image":"font.msdf.rgba","width":64,"height":64,"size":48.0,"px_range":4.0,"line_height":48.0,"glyphs":{"A":{"x":0,"y":0,"w":24,"h":32,"advance":28.0,"offset_x":2.0,"offset_y":-30.0}}}"#.to_vec())
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        text.into_owned(),
                    ))
                }
            }
        }

        let scene = Scene {
            version: 1,
            name: "cull".into(),
            demo_motion: false,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
            canvas: Canvas {
                width: 1080,
                height: 2400,
                background: [0.0, 0.0, 0.0, 1.0],
            },
            root_entities: vec![
                // 1: Zero scale -> skipped even though fill is opaque.
                EntityDef {
                    id: Some(1),
                    name: None,
                    components: Components {
                        transform: Some(Transform {
                            scale_x: 0.0,
                            scale_y: 1.0,
                            ..Transform::default()
                        }),
                        shape_sdf: Some(ShapeSdf {
                            z_layer: 0.0,
                            shape: ShapeKind::Circle,
                            size: [40.0, 40.0],
                            corner_radius: 20.0,
                            fill: [1.0, 1.0, 1.0, 1.0],
                            border: [1.0, 1.0, 1.0, 1.0],
                            border_width: 0.0,
                            shadow_feather: 0.0,
                            shadow_offset: [0.0, 0.0],
                            shadow_strength: 0.0,
                            clip_rect: None,
                        }),
                        ..Components::default()
                    },
                },
                // 2: Transparent SDF with no visible border -> skipped.
                EntityDef {
                    id: Some(2),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        shape_sdf: Some(ShapeSdf {
                            z_layer: 0.0,
                            shape: ShapeKind::Circle,
                            size: [40.0, 40.0],
                            corner_radius: 20.0,
                            fill: [1.0, 1.0, 1.0, 0.0],
                            border: [1.0, 1.0, 1.0, 1.0],
                            border_width: 0.0,
                            shadow_feather: 0.0,
                            shadow_offset: [0.0, 0.0],
                            shadow_strength: 0.0,
                            clip_rect: None,
                        }),
                        ..Components::default()
                    },
                },
                // 3: Hollow border-only SDF (fill alpha = 0, border alpha = 1, width > 0) -> kept.
                EntityDef {
                    id: Some(3),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        shape_sdf: Some(ShapeSdf {
                            z_layer: 0.0,
                            shape: ShapeKind::Circle,
                            size: [40.0, 40.0],
                            corner_radius: 20.0,
                            fill: [1.0, 1.0, 1.0, 0.0],
                            border: [0.0, 1.0, 1.0, 1.0],
                            border_width: 4.0,
                            shadow_feather: 0.0,
                            shadow_offset: [0.0, 0.0],
                            shadow_strength: 0.0,
                            clip_rect: None,
                        }),
                        ..Components::default()
                    },
                },
                // 4: Transparent SpriteRenderer -> skipped.
                EntityDef {
                    id: Some(4),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        sprite_renderer: Some(SpriteRenderer {
                            atlas: "ui.atlas.json".into(),
                            frame: "box".into(),
                            color: [1.0, 1.0, 1.0, 0.0],
                            z_layer: 0.0,
                        }),
                        ..Components::default()
                    },
                },
                // 5: Transparent NineSlice -> skipped.
                EntityDef {
                    id: Some(5),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        nine_slice: Some(NineSlice {
                            atlas: "ui.atlas.json".into(),
                            frame: "box".into(),
                            border: [4.0; 4],
                            color: [1.0, 1.0, 1.0, 0.0],
                            z_layer: 0.0,
                        }),
                        ..Components::default()
                    },
                },
                // 6: Transparent TextMsdf -> skipped.
                EntityDef {
                    id: Some(6),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        text_msdf: Some(TextMsdf {
                            font: "font.msdf.json".into(),
                            text: "A".into(),
                            size: 48.0,
                            color: [1.0, 1.0, 1.0, 0.0],
                            z_layer: 0.0,
                            max_width: None,
                            align: TextAlign::Left,
                            dynamic: false,
                        }),
                        ..Components::default()
                    },
                },
                // 7: Empty TextMsdf -> skipped.
                EntityDef {
                    id: Some(7),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        text_msdf: Some(TextMsdf {
                            font: "font.msdf.json".into(),
                            text: String::new(),
                            size: 48.0,
                            color: [1.0, 1.0, 1.0, 1.0],
                            z_layer: 0.0,
                            max_width: None,
                            align: TextAlign::Left,
                            dynamic: false,
                        }),
                        ..Components::default()
                    },
                },
            ],
        };

        let app = GameApp::from_scene_with_source(
            scene,
            1,
            Arc::new(MemoryAssets),
            "scenes/cull.scene.json",
        )
        .unwrap();
        let quads = app.quads();
        assert_eq!(quads.len(), 1, "only the border-only SDF quad should emit");
        assert_eq!(quads[0].flags[0], QUAD_FLAG_SDF);
    }

    fn trimmed_frame() -> AtlasFrame {
        AtlasFrame {
            x: 0,
            y: 0,
            w: 20,
            h: 10,
            source_w: Some(40),
            source_h: Some(30),
            trim_x: Some(6),
            trim_y: Some(4),
        }
    }

    #[test]
    fn untrimmed_frames_keep_the_transform_origin() {
        let frame = AtlasFrame::new(0, 0, 16, 8);
        let transform = Transform {
            x: 100.0,
            y: 50.0,
            rot: 0.7,
            scale_x: 2.0,
            scale_y: 3.0,
        };
        let (center, size) = frame_placement(&frame, &transform);
        assert_eq!(center, [transform.x, transform.y]);
        assert_eq!(size, [32.0, 24.0]);
    }

    #[test]
    fn trimmed_frames_keep_their_trimmed_size_and_shift_to_the_source_centre() {
        let frame = trimmed_frame();
        let transform = Transform {
            x: 100.0,
            y: 50.0,
            ..Transform::default()
        };
        let (center, size) = frame_placement(&frame, &transform);
        assert_eq!(
            size,
            [20.0, 10.0],
            "the quad must stay frame.w x frame.h, never stretched to the source size"
        );
        // Trimmed rect centre (6 + 10, 4 + 5) = (16, 9) in a 40x30 source whose
        // centre is (20, 15): the kept pixels sit up-left of the sprite centre.
        assert_eq!(center, [96.0, 44.0]);
    }

    #[test]
    fn trimmed_offsets_scale_with_the_transform() {
        let frame = trimmed_frame();
        let transform = Transform {
            x: 0.0,
            y: 0.0,
            scale_x: -2.0,
            scale_y: 4.0,
            ..Transform::default()
        };
        let (center, size) = frame_placement(&frame, &transform);
        assert_eq!(size, [40.0, 40.0]);
        // Negative x scale mirrors the trim offset (+8 instead of -8); y is 4x.
        assert_eq!(center, [8.0, -24.0]);

        let mut out = Vec::new();
        push_sprite_quad(
            &mut out,
            &frame,
            &transform,
            [0.1, 0.2, 0.9, 0.8],
            [1.0; 4],
            1,
            0.0,
            false,
            0,
            [0.0; 4],
        );
        assert_eq!(out[0].uv_min_max, [0.9, 0.2, 0.1, 0.8]);
    }

    #[test]
    fn trimmed_sprite_emits_the_trimmed_quad() {
        let mut frames = std::collections::BTreeMap::new();
        frames.insert("sprite".to_owned(), trimmed_frame());
        let mut app = GameApp::from_scene(
            Scene {
                version: 1,
                name: "trim".into(),
                demo_motion: false,
                ui: None,
                tweens: Vec::new(),
                transitions: Vec::new(),
                particle_emitters: Vec::new(),
                flipbooks: Vec::new(),
                prefabs: Default::default(),
                instances: Vec::new(),
                canvas: Canvas {
                    width: 128,
                    height: 128,
                    background: [0.0, 0.0, 0.0, 1.0],
                },
                root_entities: vec![EntityDef {
                    id: None,
                    name: None,
                    components: Components {
                        transform: Some(Transform {
                            x: 64.0,
                            y: 64.0,
                            ..Transform::default()
                        }),
                        sprite_renderer: Some(SpriteRenderer {
                            atlas: "trim.atlas.json".into(),
                            frame: "sprite".into(),
                            color: [1.0, 1.0, 1.0, 1.0],
                            z_layer: 0.0,
                        }),
                        ..Components::default()
                    },
                }],
            },
            1,
        )
        .unwrap();
        app.atlases.insert(
            "trim.atlas.json".to_owned(),
            AtlasAsset {
                reference: "trim.atlas.json".into(),
                meta_path: "trim.atlas.json".into(),
                image_path: "trim.rgba".into(),
                meta: AtlasMeta {
                    version: 1,
                    image: "trim.rgba".into(),
                    width: 64,
                    height: 64,
                    frames,
                    filter: Default::default(),
                },
                texture_slot_id: 1,
            },
        );
        let quads = app.quads();
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].flags[0], 0, "sprite mode");
        // model_matrix translation is cols 12..14.
        assert_eq!(quads[0].model_matrix[12], 60.0);
        assert_eq!(quads[0].model_matrix[13], 58.0);
        // Half extents are the trimmed half size (20x10 -> 10x5).
        assert_eq!(quads[0].model_matrix[0], 10.0);
        assert_eq!(quads[0].model_matrix[5], 5.0);
    }

    #[test]
    fn scene_load_transition_fades_in_and_reports_finished_once() {
        let mut scene = scene();
        scene.transitions = vec![TransitionDef {
            kind: TransitionKindName::Fade,
            out_seconds: 0.1,
            in_seconds: 0.1,
        }];
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut finished = 0;
        for _ in 0..20 {
            app.step();
            match app.take_transition_event() {
                transition::TransitionEvent::Finished => finished += 1,
                transition::TransitionEvent::Swapped => {
                    panic!("a load-in transition must not report Swapped")
                }
                transition::TransitionEvent::None => {}
            }
        }
        assert_eq!(finished, 1, "Finished must fire exactly once");
        assert_eq!(
            app.take_transition_event(),
            transition::TransitionEvent::None,
            "taking the event must clear it"
        );
    }

    #[test]
    fn transition_event_stays_latched_until_taken() {
        let mut scene = scene();
        scene.transitions = vec![TransitionDef {
            kind: TransitionKindName::Fade,
            out_seconds: 0.05,
            in_seconds: 0.05,
        }];
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        for _ in 0..30 {
            app.step();
            if app.transition_event != transition::TransitionEvent::None {
                break;
            }
        }
        let event = app.transition_event;
        assert_ne!(event, transition::TransitionEvent::None);
        for _ in 0..3 {
            app.step();
        }
        assert_eq!(app.transition_event, event);
        assert_eq!(app.take_transition_event(), event);
        assert_eq!(
            app.take_transition_event(),
            transition::TransitionEvent::None
        );
    }

    #[test]
    fn reload_keeps_the_slot_of_an_atlas_that_stays_loaded() {
        struct AtlasSource;
        impl AssetSource for AtlasSource {
            fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
                let text = path.to_string_lossy();
                let image = if text.ends_with("a.atlas.json") {
                    "a.rgba"
                } else if text.ends_with("b.atlas.json") {
                    "b.rgba"
                } else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        text.into_owned(),
                    ));
                };
                Ok(format!(
                    r#"{{"version":1,"image":"{image}","width":8,"height":8,"frames":{{}}}}"#
                )
                .into_bytes())
            }
        }

        fn sprite_scene(second: bool) -> Scene {
            let mut entities = vec![EntityDef {
                id: Some(1),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    sprite_renderer: Some(SpriteRenderer {
                        atlas: "b.atlas.json".into(),
                        frame: "f".into(),
                        color: [1.0; 4],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            }];
            if second {
                entities.push(EntityDef {
                    id: Some(2),
                    name: None,
                    components: Components {
                        transform: Some(Transform::default()),
                        sprite_renderer: Some(SpriteRenderer {
                            atlas: "a.atlas.json".into(),
                            frame: "f".into(),
                            color: [1.0; 4],
                            z_layer: 0.0,
                        }),
                        ..Components::default()
                    },
                });
            }
            Scene {
                version: 1,
                name: "slots".into(),
                demo_motion: false,
                ui: None,
                tweens: Vec::new(),
                transitions: Vec::new(),
                particle_emitters: Vec::new(),
                flipbooks: Vec::new(),
                prefabs: Default::default(),
                instances: Vec::new(),
                canvas: Canvas {
                    width: 100,
                    height: 100,
                    background: [0.0; 4],
                },
                root_entities: entities,
            }
        }

        let source: Arc<dyn AssetSource> = Arc::new(AtlasSource);
        let mut app = GameApp::from_scene_with_source(
            sprite_scene(false),
            1,
            source,
            "scenes/slots.scene.json",
        )
        .unwrap();
        assert_eq!(app.atlases["b.atlas.json"].texture_slot_id, 1);

        // The added atlas sorts before `b`, so a naive alphabetical allocator
        // would move `b` to slot 2 and desynchronise the GPU binding.
        app.reload_scene(sprite_scene(true)).unwrap();
        assert_eq!(
            app.atlases["b.atlas.json"].texture_slot_id, 1,
            "a still-loaded atlas must keep its GPU slot id"
        );
        assert_eq!(app.atlases["a.atlas.json"].texture_slot_id, 2);
    }
}
pub mod viewport;
