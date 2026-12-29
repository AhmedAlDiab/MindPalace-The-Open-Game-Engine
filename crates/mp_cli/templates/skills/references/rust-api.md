# Rust & Luau

```rust
use mp_runtime::prelude::*;
type MyState = u32;
#[derive(Default)]
pub struct MyGame;
impl GamePlugin for MyGame {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<MyState>("MyState");
        app.add_fixed_system(FixedStage::Update, my_system);
    }
    // Optional fn audio_bank: see audio-and-fx.md
}

fn my_system(app: &mut GameApp) {
    for ev in app.touch_events() { let _ = ev.timestamp_us; }
    let _ = app.rng_mut().next_f32();
}
```

`app.spawn() -> (StableId, Entity)`, `spawn_with_id entity find_named despawn`.
`app.world().world().get::<&Transform>(e)`; `snapshot()` includes `state_hash`.
`push_touch_event(TouchEvent { pointer_id,x,y,phase,timestamp_us })` (monotonic).
`MpWorld`: `try_spawn()`/`try_allocate()` give `None` at `u64::MAX`.

```rust
let s = app.storage_mut();
s.set("slot1", b"data")?;
let bytes = s.read("slot1")?; // StorageError::NotFound
s.save_versioned("cfg", 1, &42u32)?;
let cfg: u32 = s.load_versioned("cfg", 1)?;
s.remove("slot1")?;
```

`PlayerHost::new_with_plugin(&android_app, Arc::new(MyGame))` (data-only: `new`).
`request_haptic`, `back_pressed()`, `request_storage(StorageRequest::{Read,Save,Delete,List,Flush})`,
`take_storage_reply()`, `dropped_storage_reply_count()`. Flush on Pause.

`Collider2d::new(ColliderShape2d::Circle { radius: 16.0 })` beside `Transform`.
`CollisionWorld::new()` allocates; `rebuild(app.world())`, `query_*`, `raycast`,
`overlap_pairs` 0-alloc, sorted by `StableId`. `dropped_colliders()`.

`utc_date utc_day_index daily_seed utc_timestamp_secs`;
`mp sim --time <i64>` or `--date` (default 2026-01-01).
`gesture_events()`: Tap, `LongPress{pos,held_ticks}`, Swipe, DragEnd;
`dropped_gesture_count()`. Pause drops touches; hitstop buffers.
`mp record`: UI touches/seed/date/insets
(CLI > replay > manifest > default). `mp bisect`, `mp trace --entity <id>`.

`camera_rig_mut()`: `CameraFollow::Entity(id)`, `screen_to_world unshaken_view world_to_screen_unshaken set_zoom_limits`, atomic `fit_bounds`/`snap_to_bounds`.
`hitstop(n)`, `set_time_scale world_dt add_unscaled_system` (pause UI).
`Parent{entity}` (<=16 links), `world_transform(id)`, `EntityPool::<32>`.

`request_scene_swap(p)` (`TransitionEvent::Swapped`); `push_scene`/`pop_scene` (<=8).
`load_font load_atlas`: stable slots. Refresh UI on `scene_revision()`, textures
on `asset_revision()`; `take_scene_error()`.

Shots: `request_screenshot(save/share/capture)`, `take_screenshot()`, `F12`.
`GestureConfig::swipe_max_ticks`=36; `set_gesture_config`→`bool`.
`MAX_SIM_TICKS=1_000_000`; `load_data_bytes(ref)` (<=4MiB).
`mp_physics_2d` (opt-in, 0-alloc): `PhysicsWorld2D PhysicsConfig RigidBody2D`,
`ColliderShape::{Circle,Box,ConvexPolygon}`, `Material2D PinJoint2D GravityWell2D dropped_contacts`.
3D: `GamePlugin::render_stage`, `Vertex3D` (36B), `Mesh3D::upload Camera3D::{orthographic,project_to_canvas,unproject_ray} Camera3DRig DepthOps3D draw_frame_over`, `MPM2` `load_mesh_bytes`.
v0.20: `is_key_down/just_pressed/keys_pressed`; `tilemap_astar`; `OverlayState::{set_overlay_text,show_banner}`; `mp_web::{start_3d,start_hybrid_3d_with_setup,DrawList3D}`.

## Luau (`mp_script`)

`mp new --template luau` or `[features] scripting = true`. Stage 1 checks
`--!strict`, syntax and policy, not types (optional external `luau-analyze`).
Use flat `mp.*` in scoped `ScriptPlugin` callbacks `on_{init,tick,gesture,ui}(state,...)`:

```luau
--!strict
return {on_init = function(state)
    local id = mp.spawn("coin", 20, 40)
    if id then mp.tween_pos(id, 80, 40, 0.5) end
    mp.ui_text("score", "0")
    mp.play_note("sine", 440, 0.1)
end}
```

Prefix `mp.`. Strict types, finite numbers, integral IDs 0..2^53-1.
Invalid new reads/creation: nil; writes: false. Warm ordinary calls can be allocation-free;
structural edits, storage writes, assets and queue work may allocate.

- `entity(name)` or ID; `pos`, `scale`, `rot`, `visible` and `set_*`.
  `tick()`, `dt()`, `utc_secs()`, `rng()`, `rng_range(min,max)`, `sin`/`cos`, `log`, `haptic`.
- Cold `spawn(prefab,x,y)` returns ID; `despawn(id)` needs live entity.
- `set_frame(id,frame)` needs loaded atlas; `set_tint(id,r,g,b,a)` sprite/shape, channels 0..1.
- `tween_pos(id,x,y,seconds)` (>=0); `stop_tween(id)` script motion only.
- `ui_create_badge(name,label)` returns scene-local handle for `ui_remove(handle)`.
  Queued `ui_text ui_visible ui_toggle ui_slider ui_disabled ui_color`: kinds/caps in scene-and-ui.md.
- `camera_set_position(x,y)` clears `camera_follow(id)`; `camera_set_zoom(zoom)` within rig
  limits (default 0.01..1024); `camera_shake(amount)` 0..1.
- `tile_get(id,col,row)`/`tile_set(id,col,row,ascii)` use numeric printable ASCII,
  live zero-based ragged rows, legend or implicit space/dot air. No resizing.
- `storage_set(key,value)`/`storage_get(key)`: 1-57 B ASCII alphanumeric or `_.-`, no leading
  dot or `..`; auto-prefix `script.`. UTF-8 <=4096 B in shared `MemoryStorage` session RAM,
  not host saves or snapshots.
- `play_sfx(clip,gain?,pitch?,bus?)`, `play_note(wave,hz,seconds,gain?,bus?)`:
  audio-and-fx.md for limits. Stock generated scripting has no bank.
  Never drive simulation from device results.
- `scene_load(path)`, `scene_push(path)`, `scene_pop()` report acceptance, not completion.
  Use validated asset-relative `/` paths ending `.json` (<=1024 B), configured source,
  stack max 8. `state` survives scene changes and hot reload; re-resolve IDs.
