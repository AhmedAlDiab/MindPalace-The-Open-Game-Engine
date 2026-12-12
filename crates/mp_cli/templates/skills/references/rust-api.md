# Rust API reference

One import covers math, ECS, runtime, UI, audio, storage and platform:

```rust
use mp_runtime::prelude::*;
```

## Plugin skeleton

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
        let _ = ev.timestamp_us; // monotonic microseconds within this run
    }
    let _ = app.rng_mut().next_f32(); // DeterministicRng
}
```

## ECS + world

- `app.spawn() -> (StableId, Entity)`, `app.spawn_with_id(id)`, `app.entity(id)`,
  `app.find_named("player")`, `app.despawn(id)`.
- `use mp_schema::Transform;` for `app.world().world().get::<&Transform>(entity)`.
- `app.snapshot()` → `{tick, time_seconds, state_hash, entities}`;
  `app.canonical_state_string()` for byte-stable dumps.
- Touch: `app.push_touch_event(TouchEvent { pointer_id: 0, x: 8.0, y: 4.0,
  phase: TouchPhase::Down, timestamp_us: 1000 })`; read `app.touch_events()`.

## Storage (deterministic, in-memory)

```rust
app.storage_mut().set("slot1", b"data")?; // deterministic, in-memory
let bytes: Vec<u8> = app.storage().read("slot1")?; // StorageError::NotFound
app.storage_mut().save_versioned("cfg", 1, &42u32)?;
let cfg: u32 = app.storage().load_versioned("cfg", 1)?;
app.storage_mut().remove("slot1")?;
```

## Platform services (Android)

```rust
use mp_android::AndroidPlatform;
use mp_platform::EngineShim;

let shim = EngineShim::new(AndroidPlatform::new(android_app.clone())); // AndroidApp
shim.haptics().play(HapticKind::Light);
shim.haptics().play_primitive(HapticPrimitive::Tick, 0.8); // 0.0..=1.0
shim.storage().save("k", b"v"); // async service; reply arrives as StorageEvent
shim.storage().flush();        // on Pause
shim.dispatch(UiCommand::Toast { message: "hi".into() });
while let Some(ev) = shim.poll_event() { /* handle PlatformEvent */ }
```

Back press: `PlatformEvent::BackPress` — dismiss UI modals first, else
dispatch `UiCommand::ExitToHome` (player host) — never finish directly.

## Vector primitives

`QuadInstance::{line, capsule, capsule_glow}` draw strokes, round bars and glowing ticks.

## Collision

`Collider2d::new(ColliderShape2d::Circle { radius: 16.0 })` beside a `Transform`.
`CollisionWorld::new()` allocates once; `rebuild(app.world())`, `query_*`,
`raycast` and `overlap_pairs` allocate nothing and sort by `StableId`.

GameApp storage is in-memory; `EngineShim::storage()` is the async platform service.

## Dates, gestures and replay

`app.utc_date()`, `utc_day_index()`, `daily_seed(salt)` are device-stable.
`mp sim` pins `2026-01-01` (`--date` overrides); replay timestamps default to
`tick * 1_000_000 / 60`. Configure `GestureConfig`; read `app.gesture_events()`
after a positive tick: fixed-capacity events include tap, swipe and drag.
Fixed systems read styled clicks via `app.ui_events()`; pause menus can consume
touches from an `unscaled_system`. `mp record <path> --out input.json` captures
desktop gameplay input for `mp sim`/`mp check`; `mp bisect` finds divergence,
and `mp trace --entity player` prints a tick timeline.

## Camera, time and reuse

`app.camera_rig_mut()` sets follow (`CameraFollow::Entity(id)`), bounds, zoom
and trauma. `camera_rig().screen_to_world(p, canvas)` maps canvas input.
`app.hitstop(3)` freezes 3 ticks; `set_time_scale(0.5)` slows world dt.
Systems use `app.world_dt()`; `add_unscaled_system(fn)` runs during freeze.
`Parent { entity: id.raw() }` composes local transforms (16 links max);
`app.world_transform(id)` reads world pose. `EntityPool::<32>::new()` uses
`register/acquire/release/iter_active/clear`; ECS visibility is caller-owned.

## Lifecycle auto-save

On `LifecycleEvent::Pause`, call `self.shim.flush_storage()` after pending writes.

## Render pipeline & build errors

`RenderPipeline::draw(&mut self, frame: &mut FrameContext)` records into the
shared encoder (`LoadOp::Load` unless `clears_color()`); `FrameContext` carries
gpu/device/queue/encoder/view/format/width/height + `clear_this_pass`.
`CameraView.rotation_rad: f32` rotates screen↔world mapping. Desktop preview:
`PreviewOptions.initial_window_size: (u32, u32)` (min 180×320).
`GameApp::from_scene*` fails with `BuildError` (`InvalidHierarchy`,
`DuplicateCamera`, `DuplicateId(u64)`, `Asset(String)`).
