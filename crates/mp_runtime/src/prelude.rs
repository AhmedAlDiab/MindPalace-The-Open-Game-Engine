//! Single-import prelude for game code.
//!
//! `use mp_runtime::prelude::*;` brings every type a typical MindPalace game
//! touches — core math, ECS, runtime, UI, audio, storage and platform — into
//! scope in one line, so agent-written games never need to know which crate a
//! type lives in. Grows staged per milestone; only items that already exist
//! are re-exported.

pub use crate::host_requests::{
    ClipboardReply, ImeEvent, ImeEventKind, ImeRequest, MAX_CLIPBOARD_BYTES, MAX_IME_TEXT_BYTES,
};
pub use crate::runtime_assets::MAX_DATA_BYTES;
pub use crate::viewport::{
    canvas_rect_to_physical, canvas_to_physical_scale, physical_to_canvas_scale,
};
pub use crate::{
    AdRequest, AdState, HapticRequest, ScreenshotAction, ScreenshotCapture, ScreenshotReply,
    ScreenshotRequest, StorageRequest,
};
pub use crate::{EntityPool, TimeControl};
pub use mp_audio::{
    Adsr, AdsrEnvelope, AudioBus, AudioCue, AudioCueQueue, AudioHandle, Chord, ClipBank, ClipId,
    ComboLadderConfig, ComboPitchLadder, CooldownGate, MAX_AUDIO_CUES, Scale, SynthNote, Waveform,
    bake_synth_clip, chord_midi, midi_to_hz, noise_burst, scale_midi, tone_sweep,
};
pub use mp_core::geom::{
    ArcLengthTable, CircleSweepHit, SegmentHit, catmull_rom_eval, clip_polygon_sutherland_hodgman,
    cubic_bezier_eval, density_weighted_centroid, point_in_polygon, polygon_centroid,
    polygons_overlap, rect_polygon_overlaps, segment_intersection, signed_area,
    slice_polygon_halfplane, sweep_circle_aabb, sweep_circle_circle, sweep_circle_segment,
    triangulate_ear_clip,
};
pub use mp_core::serde_array;
pub use mp_core::{
    Aabb2d, Circle2d, Color, DeterministicRng, Easing, Ray2d, RayHit2d, Spring1d, Spring2d,
    SpringConfig, SpringError, StableId, Vec2, raycast_aabb, raycast_circle,
};
pub use mp_ecs::{Entity, MpWorld};
pub use mp_platform::replies::{
    AdReply, BannerEventKind, BannerReply, ConsentReply, decode_ad_reply, decode_banner_reply,
    decode_consent_reply,
};
pub use mp_platform::replies_billing::{
    AuthReply, BillingReply, GpgsOpReply, ProductInfo, PurchaseInfo, PurchaseSource, PurchaseState,
    decode_auth_reply, decode_billing_reply, decode_billing_reply_with_source,
    decode_gpgs_op_reply,
};
pub use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
pub use mp_platform::{
    AdEventKind, AdEventReply, AdKind, AdService, BillingProductType, HapticKind, HapticPrimitive,
    PlatformEvent, SafeAreaInsets, UiCommand, decode_ad_event,
};
pub use mp_schema::{
    Camera3DComponent, Collider2d, ColliderShape2d, CustomData, Material2d, Mesh3D, NineSlice,
    Parent, Primitive3D, ScreenSpace, ShapeKind, ShapeSdf, SpriteOptions, SpriteRenderer,
    TextAlign, TextMsdf, TileDef, Tilemap, Transform, Visible,
};

pub use crate::action_map::{
    ActionMap, InputBinding, MAX_ACTION_NAME_BYTES, MAX_ACTIONS, MAX_BINDINGS_PER_ACTION,
};
pub use crate::anim_sm::{
    AnimEvent, AnimHandle, AnimSmPool, AnimState, AnimStateMachine, FrameMarker,
};
pub use crate::camera::{CameraBounds, CameraFollow, CameraRig, CameraShakeConfig};
pub use crate::canvas_space::CanvasSpace;
pub use crate::collision::{
    BouncePoint, CollisionWorld, EntityRayHit, EntitySweepHit, OverlapPair, SeparationConfig,
    WaypointFlowConfig, lane_flow_steering,
};
pub use crate::feel::{GameFeelConfig, HitFlash, Knockback, SquashSpring};
pub use crate::flipbook::FlipbookPool;
pub use crate::flipbook::{FlipbookClip, FlipbookClipId};
pub use crate::game_phase::{GamePhase, GamePhaseState};
pub use crate::gamepad::{GamepadAxis, GamepadButton, GamepadState, MAX_GAMEPADS};
pub use crate::gameplay_helpers::{CooldownTimer, PathFollower};
pub use crate::grid::procgen::{
    BLOB47_COUNT, blob47_mask, blob47_tile_index, fbm_2d, hash_grid_2d, value_noise_2d,
};
pub use crate::grid::{
    CardinalDir, DropShadow, EdgeSockets, FixedGraph, GraphEdge, GridCoord, GridSearchScratch,
    HexCoord, HexGrid, HexOrientation, IsoGrid, IsoProjection, NeighborEdge, OccupancyBoard,
    Polyomino, Pulse, PulseRouter, SquareGrid, astar_path, bfs_path, build_door_graph,
    connected_components, drop_shadow_for_height, edge_matches, flood_fill, for_each_in_radius,
    for_each_in_square, iso_depth_key, iso_extruded_pos, iso_sort_key, iso_z_layer,
};
pub use crate::keyboard::{KeyboardState, MAX_KEY_LEN, MAX_KEYS};
pub use crate::locale::{PluralCategory, StringTable, plural_category, pseudolocalize};
pub use crate::motion::MotionError;
pub use crate::overlay::{MAX_OVERLAY_BYTES, OverlayState};
pub use crate::particles::{EmitterSpec, ParticlePool};
pub use crate::physics_bridge::{Physics2dBridge, SceneColliderDesc};
pub use crate::platformer::{MovingPlatform, PlatformerFeel};
pub use crate::pointer_look::PointerLookState;
pub use crate::pointer_owner::{MAX_POINTER_SLOTS, PointerOwnership};
pub use crate::save::{
    MAX_MIGRATION_HOPS, MigrationError, MigrationFn, MigrationStep, MigrationTable,
};
pub use crate::storage::{SaveError, VersionedSave};
pub use crate::tilemap::{TileHit, TileRayHit};
pub use crate::tilemap_grid::TilemapGrid;
pub use crate::tilemap_ops::y_sort_depth;
pub use crate::timeline::{TimelineHandle, TimelinePool, TweenSpec, TweenTimeline};
pub use crate::transition::{SceneTransition, TransitionEvent, TransitionKind};
pub use crate::tween::{TweenPool, TweenProperty};
pub use crate::tween_pool::{Tween, TweenLoop, TweenPool as ScalarTweenPool};
pub use crate::ui::{
    ModalStack, Spotlight, ToastQueue, UiMutations, UiTheme, UiTree, WidgetEvent, WidgetEventSink,
    ui_tree_for,
};
pub use crate::{
    EntityGroup, FixedStage, GameApp, GamePlugin, PRIMARY_POINTER_ID, PlaytestHint, RenderStage,
    RenderStageFuture, TouchEvent, TouchPhase,
};
pub use crate::{GestureConfig, GestureEvent, GestureKind, SwipeDir4, SwipeDir8};
pub use crate::{LevelFailure, LevelSolveOutcome, LevelSpec};
pub use crate::{StrokeConfig, StrokeEvent, SweepShape, SweepTarget};

// `Arc` is part of the copy-paste `GamePlugin::audio_bank` signature, so the
// prelude re-exports it: the skill pack's snippet must compile with one import.
pub use std::sync::Arc;
