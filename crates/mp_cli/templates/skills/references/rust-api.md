# Rust API reference

Import the prelude:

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
        let _ = ev.timestamp_us; // monotonic microseconds
    }
    let _ = app.rng_mut().next_f32();
}
```

## ECS + world

- `app.spawn() -> (StableId, Entity)`, `app.spawn_with_id(id)`, `app.entity(id)`,
  `app.find_named("player")`, `app.despawn(id)`.
- `use mp_schema::Transform;` for `app.world().world().get::<&Transform>(entity)`.
- `app.snapshot()` → `{tick, time_seconds, state_hash, entities}`;
  `app.canonical_state_string()` for stable dumps.
- Touch: `app.push_touch_event(TouchEvent { pointer_id: 0, x: 8.0, y: 4.0,
  phase: TouchPhase::Down, timestamp_us: 1000 })`; `app.touch_events()` reads it.
- Raw hecs: `insert_one(entity, component)`; drop query borrows before mutation.

## Storage (deterministic, in-memory)

```rust
app.storage_mut().set("slot1", b"data")?;
let bytes: Vec<u8> = app.storage().read("slot1")?; // StorageError::NotFound
app.storage_mut().save_versioned("cfg", 1, &42u32)?;
let cfg: u32 = app.storage().load_versioned("cfg", 1)?;
app.storage_mut().remove("slot1")?;
```

## Host services

`PlayerHost::new_with_plugin(&android_app, Arc::new(MyGame))` registers before
load and installs audio once; `PlayerHost::new` is data-only.
`app.request_haptic(HapticKind::Light)` queues allocation-free; hosts drain
`take_haptics()`. `back_pressed()` lasts one tick only if UI did not consume Back.
`request_storage(StorageRequest::{Read,Save,Delete,List,Flush})` queues host
persistence (Android EngineShim, desktop FileStorage). Consume replies once with
`take_storage_reply()`; check `dropped_storage_reply_count()`. Hosts flush on Pause.

## Collision

`Collider2d::new(ColliderShape2d::Circle { radius: 16.0 })` beside a `Transform`.
`CollisionWorld::new()` allocates; `rebuild(app.world())`, `query_*`,
`raycast` and `overlap_pairs` do not, sorting by `StableId`.

## Dates, gestures and replay

`utc_date()`, `utc_day_index()`, `daily_seed(salt)`, `utc_timestamp_secs()` share
UTC. `mp sim --time <i64>` conflicts with `--date`; default 2026-01-01.
Read `gesture_events()` in fixed systems: Tap, `LongPress { pos, held_ticks }`,
Swipe and drag. Flicks emit Swipe plus DragEnd; LongPress suppresses Tap.
`dropped_gesture_count()` counts overflow; snap reports non-zero counts.
Pause discards gameplay touches; hitstop buffers them. Unscaled systems serve
pause menus. `mp record PATH --out input.json` includes UI touches, seed/date/insets;
precedence: CLI, replay, manifest, default. Legacy files work.
`mp bisect` finds divergence; `mp trace --entity player` prints its timeline.

## Camera, time and reuse

`app.camera_rig_mut()` sets follow (`CameraFollow::Entity(id)`), bounds, zoom,
trauma. `camera_rig().screen_to_world(p, canvas)` maps input.
`app.hitstop(3)` freezes 3 ticks; `set_time_scale(0.5)` slows world dt.
Systems use `app.world_dt()`; `add_unscaled_system(fn)` runs during freeze.
`Parent { entity: id.raw() }` composes local transforms (16 links max);
`app.world_transform(id)` reads pose. `EntityPool::<32>::new()` uses
`register/acquire/release/iter_active/clear`; ECS visibility is caller-owned.

## Scenes and assets

`request_scene_swap(path)` applies at `TransitionEvent::Swapped`;
`push_scene(path)`/`pop_scene()` manage overlays (depth <= 8), preserving
plugin/audio/storage. `load_font(path)`/`load_atlas(path)` return stable
slots; hosts refresh UI on `scene_revision()`, textures on either revision
(`asset_revision()` for metadata). Check `take_scene_error()`.

## Render pipeline & build errors

`RenderPipeline::draw(&mut self, frame: &mut FrameContext)` uses the shared
encoder (`LoadOp::Load` unless `clears_color()`). `CameraView.rotation_rad`
rotates screen↔world mapping. Preview minimum: 180×320.
`GameApp::from_scene*` fails with `BuildError` (`InvalidHierarchy`,
`DuplicateCamera`, `DuplicateId(u64)`, `Asset(String)`).
