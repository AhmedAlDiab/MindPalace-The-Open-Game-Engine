# Rust API reference

One import covers math, ECS, runtime, UI, audio, storage and platform:

```rust
use mp_runtime::prelude::*;
```

## Plugin skeleton

```rust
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
        let _ = ev; // TouchEvent { pointer_id, x, y, phase }
    }
    let _ = app.rng_mut().next_f32(); // DeterministicRng
}
```

## ECS + world

- `app.spawn() -> (StableId, Entity)`, `app.spawn_with_id(id)`,
  `app.entity(id)`, `app.find_named("player")`, `app.despawn(id)`.
- `app.world().world().get::<&Transform>(entity)` reads;
  `app.world_mut().world_mut().get::<&mut Transform>(entity)` writes.
- `app.snapshot()` → `{tick, time_seconds, state_hash, entities}`;
  `app.canonical_state_string()` for byte-stable dumps.
- Touch: `app.push_touch_event(TouchEvent{..})` (live),
  `app.touch_events()` (current tick), `TouchPhase::{Down,Move,Up,Cancel}`.

## Storage (deterministic, in-memory)

```rust
app.storage_mut().save("slot1", b"data")?;
let bytes: Vec<u8> = app.storage().read("slot1")?; // StorageError::NotFound
app.storage().save_json("cfg", &serde_json::json!({"v":1}))?;
let cfg: serde_json::Value = app.storage().load_json("cfg")?;
app.storage_mut().flush()?; // SyncStorage trait (mp_platform::storage)
```

## Platform services (Android)

```rust
let shim = EngineShim::new(AndroidPlatform::new(app.clone()));
shim.haptics().play(HapticKind::Light);
shim.haptics().play_primitive(HapticPrimitive::Tick, 0.8); // intensity 0.0..=1.0
shim.storage().save("k", b"v"); // async: reply arrives as StorageEvent
shim.storage().flush();        // call from Pause handlers (auto-save)
shim.dispatch(UiCommand::Toast { message: "hi".into() });
for ev in shim.poll_event() { /* PlatformEvent variants */ }
```

Back press: `PlatformEvent::BackPress` — dismiss UI modals first, else
dispatch `UiCommand::ExitToHome` (player host) — never finish directly.

## Vector primitives

`QuadInstance::line(from, to, thickness, color, z)` draws a crisp stroke;
`capsule(center, half_len, radius, rotation, fill, border, border_width, z)`
and `capsule_glow(.., glow, feather, strength, z)` cover needles, dial ticks
and underlines with no texture.

## Dates, daily seeds and input timestamps

`app.utc_date()` → `(year, month, day)`, plus `app.utc_day_index()` and
`app.daily_seed(salt)` for "daily challenge" runs that match on every device.
Android and desktop read the live UTC clock; `mp sim` pins `utc_date()` to
`2026-01-01` so a run replays identically (`--date YYYY-MM-DD` overrides it).
`TouchEvent.timestamp_us` is a monotonic microsecond stamp within one run:
subtract two samples to measure tap latency, never compare across runs.

## Lifecycle auto-save pattern

```rust
fn on_lifecycle(&mut self, event: LifecycleEvent) {
    if matches!(event, LifecycleEvent::Pause) {
        self.shim.flush_storage(); // single-thread executor: ordered after writes
    }
}
```
