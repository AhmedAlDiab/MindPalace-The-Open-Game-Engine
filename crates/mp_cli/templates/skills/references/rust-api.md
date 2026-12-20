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
- `app.world().world().get::<&Transform>(entity)`; `snapshot()` → `{tick,time_seconds,state_hash,entities}`.
- Touch: `push_touch_event(TouchEvent { pointer_id, x, y, phase, timestamp_us })`; `touch_events()`.
- Structural edits: `MpWorld`; `try_spawn()`/`try_allocate()` return None at `u64::MAX`.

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

`Collider2d::new(ColliderShape2d::Circle { radius: 16.0 })` beside a `Transform`.
`CollisionWorld::new()` allocates; `rebuild(app.world())`, `query_*`,
`raycast` and `overlap_pairs` do not, sorting by `StableId`.
`app.dropped_colliders()` reports broadphase omissions; sim/snap omit zero counts.
Ads/resume/surface: play-services.md.

`utc_date()`, `utc_day_index()`, `daily_seed(salt)`, `utc_timestamp_secs()` share
UTC. `mp sim --time <i64>` conflicts with `--date`; default 2026-01-01.
Read `gesture_events()` in fixed systems: Tap, `LongPress { pos, held_ticks }`,
Swipe and drag. Flicks emit Swipe plus DragEnd; LongPress suppresses Tap.
`dropped_gesture_count()` counts overflow; snap reports non-zero counts.
Pause discards gameplay touches; hitstop buffers them. Unscaled systems serve
pause menus. `mp record PATH --out input.json` includes UI touches, seed/date/insets;
precedence: CLI, replay, manifest, default. Legacy files work.
`mp bisect` finds divergence; `mp trace --entity player` prints its timeline.

`app.camera_rig_mut()` sets follow (`CameraFollow::Entity(id)`), bounds, zoom,
trauma. `camera_rig().screen_to_world(p, canvas)` maps input.
`fit_bounds(min,max,padding,viewport)` smooths center/zoom; `snap_to_bounds` snaps.
Both return false atomically if infeasible; `set_zoom_limits(min,max)` constrains zoom.
`app.hitstop(3)` freezes 3 ticks; `set_time_scale(0.5)` slows world dt.
Systems use `app.world_dt()`; `add_unscaled_system(fn)` runs during freeze.
`Parent { entity: id.raw() }` composes local transforms (16 links max);
`app.world_transform(id)` reads pose. `EntityPool::<32>::new()` uses
`register/acquire/release/iter_active/clear`; ECS visibility is caller-owned.

`request_scene_swap(path)` applies at `TransitionEvent::Swapped`;
`push_scene(path)`/`pop_scene()` manage overlays (depth <= 8), preserving
plugin/audio/storage. `load_font(path)`/`load_atlas(path)` return stable
slots; hosts refresh UI on `scene_revision()`, textures on either revision
(`asset_revision()` for metadata). Check `take_scene_error()`.

`RenderPipeline::draw(&mut self, frame: &mut FrameContext)` uses the shared
encoder (`LoadOp::Load` unless `clears_color()`). `CameraView.rotation_rad`
rotates screen↔world mapping. Preview minimum: 180×320.
`GameApp::from_scene*` fails with `BuildError` (`InvalidHierarchy`,
`DuplicateCamera`, `DuplicateId(u64)`, `Asset(String)`).

Screenshots: `request_screenshot(ScreenshotRequest::save/share/capture(label))`,
`take_screenshot()`, `screenshot_replies()`. `F12` saves PNG.
`GestureConfig::swipe_max_ticks` = 36; `set_gesture_config` returns `bool`.
`CameraRig::unshaken_view()`/`world_to_screen_unshaken()` ignore shake.
`MAX_SIM_TICKS = 1_000_000`. `load_data_bytes(ref)` reads contained data (<=4MiB).
UI mutations: `ui_set_{label,toggle,slider,scroll_offset,modal_open,visible,disabled}(name,v)`.
Stroke sweep: `StrokeBuffer`/`StrokeConfig`/`StrokeEvent`. Clipboard/IME (opt-in,
0-alloc idle): `request_clipboard_read()`, `clipboard_replies()`, `request_ime_show/hide()`,
`ime_events()`. Detent haptics: `WidgetEvent::DetentTick`.
Host: `mp_tools::{fuzz,png_ops,snap_matrix,snap_query,snap_perception}`;
compiled runners support `snap --matrix/--query/--ascii/--dom/--crop` and `fuzz`.
Opt-in `mp_mobile_kit` (0 KB unused, 0-alloc): `AppFlow`, `AdPacingPolicy`,
`AutoResumeSlot`, `TutorialSequencer`, `Fsrs6` (21w `libm`), `GhostRecorder`,
`MultiAgentTrail`, `encode_ghost_into`/`decode_ghost`, `DraftBag`, `UndoStack`,
`HapticRamp`.
