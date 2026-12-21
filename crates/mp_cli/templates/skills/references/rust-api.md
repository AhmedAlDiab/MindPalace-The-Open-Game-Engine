# Rust API reference

```rust
use mp_runtime::prelude::*;
```

```rust
type MyState = u32;

#[derive(Default)]
pub struct MyGame;

impl GamePlugin for MyGame {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<MyState>("MyState");
        app.add_fixed_system(FixedStage::Update, my_system);
    }
    fn audio_bank(&self) -> Option<Arc<ClipBank>> {
        let mut bank = ClipBank::new();
        bank.add_wav(include_bytes!("hit.wav")).ok()?;
        Some(bank.into_shared())
    }
}

fn my_system(app: &mut GameApp) {
    for ev in app.touch_events() {
        let _ = ev.timestamp_us; // monotonic microseconds
    }
    let _ = app.rng_mut().next_f32();
}
```

- `app.spawn() -> (StableId, Entity)`, `spawn_with_id`, `entity`, `find_named`, `despawn`.
- `app.world().world().get::<&Transform>(e)`; `snapshot()` → `{tick,time_seconds,state_hash,entities}`.
- Touch: `push_touch_event(TouchEvent { pointer_id, x, y, phase, timestamp_us })`; `touch_events()`.
- `MpWorld`: `try_spawn()`/`try_allocate()` return `None` at `u64::MAX`.

```rust
app.storage_mut().set("slot1", b"data")?;
let bytes: Vec<u8> = app.storage().read("slot1")?; // StorageError::NotFound
app.storage_mut().save_versioned("cfg", 1, &42u32)?;
let cfg: u32 = app.storage().load_versioned("cfg", 1)?;
app.storage_mut().remove("slot1")?;
```

`PlayerHost::new_with_plugin(&android_app, Arc::new(MyGame))` (data-only: `new`).
`request_haptic`, `back_pressed()`, `request_storage(StorageRequest::{Read,Save,Delete,List,Flush})`,
`take_storage_reply()`, `dropped_storage_reply_count()`. Hosts flush on Pause.

`Collider2d::new(ColliderShape2d::Circle { radius: 16.0 })` beside `Transform`.
`CollisionWorld::new()` allocates; `rebuild(app.world())`, `query_*`, `raycast`,
`overlap_pairs` are 0-alloc, sorted by `StableId`. `dropped_colliders()` reports omissions.
Ads/resume: play-services.md.

UTC: `utc_date()`, `utc_day_index()`, `daily_seed(salt)`, `utc_timestamp_secs()`;
`mp sim --time <i64>` (conflicts w/ `--date`, default 2026-01-01).
`gesture_events()`: Tap, `LongPress{pos,held_ticks}`, Swipe, DragEnd;
`dropped_gesture_count()` counts overflow. Pause discards touches; hitstop buffers;
unscaled systems run pause UI. `mp record` saves UI touches/seed/date/insets
(CLI > replay > manifest > default). `mp bisect`, `mp trace --entity <id>`.

`camera_rig_mut()`: follow (`CameraFollow::Entity(id)`), bounds, zoom, trauma;
`screen_to_world`/`unshaken_view`/`world_to_screen_unshaken`. `fit_bounds`/`snap_to_bounds`
are atomic; `set_zoom_limits`. `hitstop(n)`, `set_time_scale`, `world_dt()`,
`add_unscaled_system`. `Parent{entity}` (<=16 links), `world_transform(id)`.
`EntityPool::<32>`: `register/acquire/release/iter_active/clear`.

`request_scene_swap(p)` (`TransitionEvent::Swapped`); `push_scene`/`pop_scene` (<=8).
`load_font`/`load_atlas` keep stable slots; refresh UI on `scene_revision()`, textures
on `asset_revision()`. Check `take_scene_error()`.
`RenderPipeline::draw(&mut FrameContext)` (`LoadOp::Load`). `BuildError` reports bad scenes.

Screenshots: `request_screenshot(save/share/capture)`, `take_screenshot()`, `F12`.
`GestureConfig::swipe_max_ticks`=36; `set_gesture_config`→`bool`.
`MAX_SIM_TICKS=1_000_000`. `load_data_bytes(ref)` (<=4MiB).
UI: `ui_set_{label,toggle,slider,scroll_offset,modal_open,visible,disabled}(name,v)`.
`StrokeBuffer`, `WidgetEvent::DetentTick`, opt-in `request_clipboard_read()`,
`request_ime_show/hide()`. Host: `mp_tools::{fuzz,png_ops,snap_matrix,snap_query,snap_perception}`.
`mp_mobile_kit` (opt-in, 0-alloc): `AppFlow`, `AdPacingPolicy`, `AutoResumeSlot`,
`TutorialSequencer`, `Fsrs6`, `GhostRecorder`, `MultiAgentTrail`, `DraftBag`, `UndoStack`, `HapticRamp`.
M13 `mp_runtime::grid` (0-alloc): `SquareGrid`, `IsoGrid` (`iso_z_layer`, `iso_extruded_pos`),
`HexCoord`/`HexGrid`, `GridSearchScratch` (`flood_fill`, `connected_components`, `bfs_path`, `astar_path`),
`FixedGraph`/`PulseRouter`, `Polyomino`/`OccupancyBoard`, `EdgeSockets`/`build_door_graph`.
`Tilemap`: `app.tilemap_{at,is_solid,query_aabb,raycast,resolve_aabb_move}`.
Levels: `GamePlugin::{levels,solve_level}` (`LevelSpec`, `LevelSolveOutcome`).
M14 `mp_core::geom` (0-alloc): `segment_intersection`, `point_in_polygon`, `signed_area`,
`polygon_centroid`, `clip_polygon_sutherland_hodgman`, `slice_polygon_halfplane`,
`triangulate_ear_clip`, `ArcLengthTable`, `sweep_circle_*`, `predict_bounce_path`,
`separation_force`, `lane_flow_steering`.
M14 `mp_render_2d`: `PolygonBatch`, `PolygonPipeline`, `push_{polyline,trail,telegraph_arrow,dashed_arc}`,
`plot_{sparkline,waveform,radar}`, `BlendMode2D::{Alpha,Additive,Multiply}`,
`StencilMaskTarget` (`Depth24PlusStencil8`), `RevealMaskPass`, `Material2dCache`.
`Material2d`: `app.{material_shader_refs,entity_material,set_material_params}`.
M15.2 `mp_physics_2d` (opt-in, 0-alloc): `PhysicsWorld2D`, `PhysicsConfig`,
`RigidBody2D`, `ColliderShape::{Circle,Box,ConvexPolygon}`, `ConvexPolygon2D`, `Material2D`,
`composite_body_properties`, `PinJoint2D`, `GravityWell2D` (`Falloff`), `dropped_contacts()`.
M16.1 3D: `GamePlugin::render_stage` (`RenderStage`), `Vertex3D` (36B packed color),
`Mesh3D::upload`, `Camera3D::orthographic`, `DepthOps3D`, `draw_frame_over`, `MPM1` `load_mesh_bytes`.
M18.1 Luau (`mp_script`, opt-in `[features] scripting = true`): `--!strict`,
`mp new --template luau`, `ScriptPlugin`; `on_{init,tick,gesture,ui}(state,...)`,
flat `mp.*` (`entity`, `pos`/`set_pos`, `scale`, `rot`, `visible`, `ui_text`,
`play_sfx`, `haptic`, `rng`, `sin`/`cos`); mid-play hot reload preserves `state`.
