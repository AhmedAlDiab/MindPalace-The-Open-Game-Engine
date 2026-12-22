# Game Development Guide

MindPalace is an Android-first, deterministic 2D/3D Rust game engine built
around one rule: **everything an AI agent needs is reachable from `mp`
without opening the engine or `android/` by hand.**

## Motion choreography

Import `mp_runtime::prelude::*` for springs, timeline and animation types plus
scene components such as `Transform`, `ShapeSdf` and `Parent`.

`Spring1d::new(position, config)` and `Spring2d::new([x,y], config)` validate
finite inputs. Config presets are `snappy()`, `bouncy()` and
`critically_damped()`. Set a target, apply an impulse or snap, then call
`step(app.world_dt())` from a fixed tick. `Spring1d` and `Spring2d` require
fixed-tick `dt` for replay determinism; never pass variable frame `dt`.
Invalid/nonpositive dt leaves the spring unchanged. The integrator uses four
ordered backward-Euler substeps per call. `snap(p)` sets both position and
target to `p` and clears velocity to zero.

`camera_rig_mut().fit_bounds(min,max,padding,viewport)` smoothly frames a world
box using the rig's smoothing; `snap_to_bounds` applies it immediately.
Padding uses world units. `set_zoom_limits(min,max)` constrains both manual
zoom and framing. Limits must be finite and ordered within the inclusive
range `0.01` to `MAX_REASONABLE_ZOOM` (`1024.0`). Invalid limits leave the
previous settings intact.
Scene `Camera2D.zoom` uses the same inclusive `0.01..=1024.0` bounds;
out-of-range values report `INVALID_ZOOM` during validation.
Invalid or infeasible requests return false atomically. Explicit follow,
position or zoom setters cancel framing; shake affects presentation only.

```rust
let spec = TweenSpec::new(id, TweenProperty::Position,
    [0.; 4], [100., 50., 0., 0.], 1., Easing::EaseOutQuad)?;
let handle = app.timelines_mut().start(TweenTimeline::new(7)
    .then(spec).with(spec).delay(0.2))?;
```

`then` advances the sequence cursor, `with` shares the previous tween's
start, and `delay` advances the cursor. Builders retain errors until atomic
`start`. There are 32 timelines with 16 steps each. Durations round up to
1/65536 of a nominal 60 Hz tick; zero duration writes its endpoint. App tweens
and timelines pause during hitstop and use scaled world time. Writes apply
after declarative effects, then app tweens, then timelines in slot order.
Within a timeline, effective write time wins; declaration order breaks ties.
At an exact chained boundary the completed endpoint renders before the next
positive-duration step starts writing on a later tick.
Use `completed_timeline_tags()` and generation-checked `cancel(handle)`.
`TweenTimeline::stagger(index, step)` shifts the entire timeline schedule by
`index * step`, for staggered per-entity spawn loops. Apply it to each completed
timeline in the loop; it does not insert spacing between that timeline's steps.

Scene flipbooks require finite `fps` in `(0, 3840]`. Tween endpoints must be
finite, and duration must be finite and nonnegative. A zero duration is valid.

Register `FlipbookClip { atlas, frames, fps, looping, z_layer }` with
`flipbooks_mut().register_clip` during loading. Clip registration may allocate;
playback, transitions and event delivery do not. Build an `AnimStateMachine`
with `.state(id, AnimState::new(clip).marker(frame,tag))` and
`.transition(from,trigger,to)`, then `start_animation(entity,machine,initial)`.
Use `anim_sms_mut().trigger(handle,tag)` or `set_state(handle,id)` to switch,
and `stop_animation(handle)` to cancel. Set `AnimState::on_complete` to carry
remaining tick time into another state; speed 0 freezes playback.

`AnimStateMachine` and scene flipbooks share the 32-slot `MAX_FLIPBOOKS` budget.
A machine has up to 8 states,
16 transitions and 8 markers per state; `fps * speed <= 3840`. The Q32 clock
emits each entry/crossed/wrapped marker without skipping frames, with a bounded
128-event buffer. Read `anim_events()` after `step()` or in next tick systems;
`anim_events()` and `completed_timeline_tags()` are cleared at the next motion
phase, including paused ticks, so paused frames never re-fire stale events.
Despawn cancels entity motion. A scene change clears pending input and motion
events. Reacquire animation and timeline handles after loading a scene, even
when the new scene reuses the same entity IDs and slots.
Legacy scene flipbooks keep their existing clocks.

When a modal is open, attach its scrollable controls to the modal. Ordinary
scroll content draws below the spotlight and scrim. The modal card draws
first within the modal, followed by its fixed children and scroll content.
Toasts draw last.

`dropped_tweens()`, `dropped_timelines()` and `dropped_anim_events()` saturate
on overflow. Nonzero counts appear in snap UI diagnostics and summaries.

## 1. Install `mp`

```powershell
cargo install --path crates/mp_cli
mp doctor
```

`mp doctor --json` reports the toolchain, GPU, and the resolved engine
checkout (`engine_root` / `engine_source` / `engine_ok`). If you keep the
engine somewhere else, record it once:

```powershell
mp doctor --record-engine-path <path-to-engine-checkout>
# or set MINDPALACE_HOME, or pass --engine-path <dir> per invocation
```

## 2. Create a game

```powershell
mp new my-game --name "My Game"                 # data-only (JSON scenes)
mp new my-game --name "My Game" --template rust # compiled Rust game
```

Every project gets a lean root `AGENTS.md` (22 lines) plus an on-demand
skill pack under `.agents/skills/mindpalace/`:

| Need | Read |
|---|---|
| Rust gameplay code | `references/rust-api.md` |
| Scenes & UI | `references/scene-and-ui.md` |
| Audio & effects | `references/audio-and-fx.md` |
| Ads, billing, Play Games | `references/play-services.md` |
| Store release | `references/android-release.md` |

Rust games start from one import: `use mp_runtime::prelude::*;`

### Camera, game feel and reusable entities

Configure the Rust-only rig through `app.camera_rig_mut()`. For example,
`set_follow(Some(CameraFollow::Entity(player)))`, `set_smoothing(0.15)`,
`set_deadzone(Some([12.0, 20.0]))`, `set_zoom(1.5)` and `add_trauma(0.4)`.
`CameraBounds` names `min_x`, `max_x`, `min_y`, `max_y`; the rig clamps the
rotated viewport footprint, centering an axis when the world is smaller.
`CameraShakeConfig` controls canvas-pixel offset, rotation and decay per second.
Shake has its own seeded stream. Scene reload preserves follow, smoothing,
deadzone, bounds and shake settings, updates base position/zoom from `Camera2D`,
and clears transient shake. The scene `Camera2D` fields remain `x`, `y`, `zoom`.

Touch coordinates are logical canvas coordinates. Use
`app.camera_rig().screen_to_world_unshaken(point, canvas_size)` for gameplay
aiming and `world_to_screen` for the inverse. UI and transition covers remain in
screen space while the world moves, zooms and shakes.

`app.hitstop(3)` freezes the next three world ticks. Overlapping requests retain
the longer freeze. `app.set_time_scale(0.5)` halves world dt (clamped to 0..=4;
non-finite values are ignored). Settings latch at tick entry: a request made by
a system affects the next tick. Fixed stages run once per positive world dt;
systems integrate using `app.world_dt()`. `app.add_unscaled_system(callback)`
runs every tick after input ingestion, using `app.unscaled_dt()`. Input, music,
camera and transitions continue during freeze; tweens, particles, flipbooks and
demo motion pause. Pending emitter bursts survive a freeze. Tick and snapshot
time retain their 60 Hz meaning.
If an `unscaled_system` consumes menu taps during a freeze, call
`clear_buffered_touches()` after handling them.

Author `"Parent": {"entity": 1}` beside a local `Transform`, or insert
`Parent { entity: parent.raw() }` through the ECS. Position composes parent
scale and rotation; rotations add and scales multiply. This TRS model does not
retain shear from rotated nonuniform scales. Parents without transforms are
identity grouping nodes. `app.world_transform(id)` reads current ECS values
without a cache. Scene validation rejects missing parents, self-links, cycles
and paths longer than 16 links. Invalid live links fall back to the child's
local pose. Snapshots retain local values and `Parent`; derived poses are not
serialized. Despawning a parent leaves its children alive.

`EntityPool::<32>::new()` keeps inline registration and activity tables.
`register(id)` adds an inactive slot; `acquire()` uses round-robin order;
`release(id)` deactivates it. `iter_active()` follows registration slot order.
`clear()` retains registrations and resets activity/order. Duplicate or full
registration fails. Pool methods allocate nothing and never spawn, despawn,
hide, or change ECS components; the game owns that behavior.

Custom render stages implement `RenderPipeline::draw(&mut self, frame:
&mut FrameContext)`, recording into the shared encoder (`LoadOp::Load` unless
the stage `clears_color()`); `FrameContext` carries gpu/device/queue/encoder/
view/format/width/height plus `clear_this_pass`. `CameraView.rotation_rad`
(f32) rotates screen↔world mapping; for gameplay input use the rig's
`screen_to_world_unshaken` so trauma shake never moves the picking point.
Desktop preview starts from `PreviewOptions.initial_window_size: (u32, u32)`
(minimum 180×320). Scene construction failures from `GameApp::from_scene*` are
`BuildError::{InvalidHierarchy, DuplicateCamera, DuplicateId(u64), Asset(String)}`.

## 3. The text-first loop

```powershell
mp map my-game --json                                                 # project index (< 2 KB)
mp scene set my-game/scenes/main.scene.json player.Transform.x 42 --dry-run --json # surgical edit
mp validate my-game --json                                            # schema + assets (exit 1)
mp check my-game --skip-snap --json                                   # composite gate (Rust + validate + sim)
mp sim my-game --ticks 600 --seed 42 --json                           # deterministic hash (exit 3 on divergence)
mp snap --scene my-game/scenes/main.scene.json --json --out frame.png # PNG + ui diagnostics (seed: flag → manifest → 42)
mp diff before.json after.json --json                                 # field-level state diff (exit 3 if they differ)
```

`mp sim --date YYYY-MM-DD` pins the observed UTC date for daily-seed logic;
headless sims default to `2026-01-01` while devices use live UTC.

Validation errors carry a `hint` (valid fields, enum values, ranges), so
scene mistakes are fixable from the JSON alone. `snap --json` includes a
`ui` block with per-widget rects and `truncated` / `overflowed` /
`out_of_bounds` flags — check the text before opening the PNG. Reports are
summary-first: pass `--verbose` to `mp snap` for the full per-widget list, and
use `mp schema digest` when you only need the component/field shapes.

### Gestures, replay and diagnosis

Use `app.set_gesture_config(GestureConfig::default())` and inspect
`app.gesture_events()` in fixed systems after recognition. Events cover Tap,
`LongPress { pos, held_ticks }`, Swipe and drag. LongPress fires once within slop and suppresses Tap;
a fast Down/Move/Move/Up flick emits Swipe before an uncancelled DragEnd.
By default (`multi_touch: false`), a second touch leaves an active drag with
its original pointer, which can keep moving, release or cancel. Overlap blocks
new gestures until all tracked pointers lift or cancel. If two fingers touch
before either starts dragging, pinch-like motion produces no gestures.
Set `multi_touch: true` to recognize gestures independently per pointer.
`dropped_gesture_count()` reports fixed-capacity overflow without allocating.
Release under slop still emits Tap after `tap_max_ticks` if LongPress has not fired.
Moving outside slop cancels LongPress for that touch; returning inside slop before
release can still emit Tap if drag has not started.
`mp snap --json` includes non-zero `dropped_gesture_count` in UI diagnostics.
Unscaled systems run before recognition; on positive world ticks, recognition
precedes `PreUpdate`, `Update` and `PostUpdate`, so all three read that tick's events.
`app.ui_events()` reads styled clicks in fixed systems. Pause discards gameplay
touches; hitstop buffers them. Paused menus use an unscaled system.

Record raw UI and gameplay touches in the desktop preview; close normally to
flush the replay file. It includes seed/date and optional safe-area `insets`; CLI flags override replay,
manifest, then defaults. Older files remain valid. `sim`, `check`, `bisect`
and `trace` share UI routing, rebuild the tree after scene changes, update layout
each tick and drain storage requests into memory after each step.
Replay `insets` are recorded host layout inputs in authored canvas units and are
outside `state_hash`. Android converts physical system and banner occupancy to
these units using the fitted canvas viewport; keep the same recorded insets when
reproducing UI input routing.

### Host services, scenes and rendering

A successful `reload_scene` clears pending touches, gestures, UI events and
back requests. A rejected reload preserves them. Uncaptured Move/Up/Cancel
events reach gameplay even when they cross a widget; an open modal still
consumes them. Scroll handoff retains the original Down timestamp. Inertia
uses successive touch timestamps with positive intervals clamped to 1–100 ms;
equal or decreasing timestamps use the legacy per-sample delta. Travel and
velocity then integrate using elapsed frame time.

Handle the result of `app.stop_music()`. Returning its stream feed is non-fatal
when the audio command queue is full: ownership is restored and the call returns
`Ok(())`, allowing a replacement to open. This does not guarantee immediate
silence: an in-progress callback can still emit old samples because it snapshots
the discard boundary once at callback entry. The next callback observes the new
boundary and discards the old tail. Failed opens return the original decode
error even when restoring the feed encounters a full command queue.

Automatic pumping during `GameApp::step` records a failure in `music_error()`
and prints it once per stream, then stops automatic pumping for that stream.
Manual `pump_music()` calls return errors directly; callers handle those results.

Cloud-save commits support `MostRecentlyModified` and `LongestPlaytime`.
Manual commits report `manual_conflict_resolution_unsupported`; unknown
non-null wire policies report `unknown_conflict_policy`, both before snapshot
open. Missing/null policies default to MostRecentlyModified. Check the
`GPGS_OP_RESULT` reply's `ok`, `error` and `conflict` fields before confirming
a save to the player.

Desktop preview clears cached UI batches and hit targets when a scene no longer
has an authored UI tree, preventing stale widgets after reload.

`PlayerHost::new_with_plugin(&android_app, Arc::new(MyGame))` registers custom
components before scene load and installs `GamePlugin::audio_bank()` once.
`request_haptic` uses a bounded queue; `take_haptics` lets hosts drain it.
Hosts offer Back to UI first. Only unconsumed Back reaches fixed systems through
the one-tick `back_pressed()` latch.
`request_storage(StorageRequest)` queues persistence; Android uses EngineShim,
desktop uses FileStorage, and replies populate `storage_mut()`. Consume each reply
once with `take_storage_reply()`; queued Save and Read each produce a reply.
Replies are consumed in FIFO order: each call removes the oldest available
reply, so drain them in a loop when several operations are queued.
`dropped_storage_reply_count()` counts rejected replies when the bounded ring is
full. Android flushes storage on lifecycle Pause.

`request_scene_swap(path)` swaps on `TransitionEvent::Swapped`.
`push_scene(path)` pauses the current scene under an additive overlay;
`pop_scene()` restores it. Depth is limited to eight scenes. Fixed systems,
plugin, audio stream and storage survive. Hosts rebuild UI on `scene_revision()`
and refresh textures on either `scene_revision()` or `asset_revision()` changes.
Loading an atlas alone preserves UI state. Inspect `take_scene_error()` on failure.
`utc_timestamp_secs()` is injectable with `mp sim --time <i64>`; this conflicts
with `--date`. Slide transitions clamp against the relevant canvas axis.

`ShapeSdf.z_layer` defaults to zero. Scroll drags capture the pointer and can
hand off from children; Toggle requires Down inside before Up changes it.
`app.particles_mut()` emits through `GameApp::quads_into`; `emit_in_aabb`
samples across the bounds and `emit_into_layer` controls depth. The pool's
reuse cursor persists after expiry, so emission history affects slot order.
`load_font`/`load_atlas` preserve existing texture slots and refresh hosts.
Android drops new Down touches outside the canvas in letterbox bars; accepted
Move/Up/Cancel touches stay clamped to canvas bounds. `TextMsdf` uses baseline
`y + size * 0.33`. `ClipBank::add_samples` accepts stereo PCM frames.
Raw hecs insertion uses `insert_one(entity, component)`; drop query borrows
before mutating the world.

```powershell
mp record my-game --out input.json --seed 42 --date 2026-01-01
mp sim my-game --input input.json --dump-state state.json
mp check my-game --input input.json --skip-snap --json
```

Compare a changed replay with a known-good baseline: `mp bisect` reports the
first divergent tick, and `mp trace` prints one entity's inclusive timeline.

```powershell
mp bisect my-game --ticks 600 --input changed.json --baseline-input good.json --json
mp trace my-game --entity player --ticks 100..140 --json
```

## 4. Ship to Google Play

In `mindpalace.toml`:

```toml
[android]
app_name = "My Game"
version_code = 7
version_name = "1.0.0"
orientation = "portrait"                 # portrait | landscape | sensor
icon_foreground = "assets/icon_fg.png"   # >= 48x48 (512x512 recommended)
icon_background = "#1B1E28"              # or a PNG path
```

Adaptive icons are synced automatically; unconfigured projects ship the
default icon, so the store never sees a missing-icon warning.

Then build both Play artifacts in one quiet call:

```powershell
mp build android --release --apk --aab --json my-game
# -> apk_path, aab_path, symbols_path (+ bytes), version_code, version_name
```

On failure you still get one JSON object: `{ok:false, error_class, log_path,
error_excerpt}` — read the excerpt, open the log only if needed.

Upload checklist:

1. Upload the `.aab` (Play Console).
2. Upload `native-debug-symbols.zip` on the same release page so native
   crashes symbolicate.
3. (Recommended) Run the audit before uploading:
   `scripts/verify-release-artifacts.ps1 -Apk <apk> -Aab <aab>`
   (aapt2 badging incl. `targetSdkVersion 36`, signature checks, symbols).
4. Add a real keystore (`android/keystore.properties`) before first upload:
   debug-signed builds are rejected by Play Console. A release build with no
   release key now stops early with exit `4` and `error_class: "signing"`
   instead of producing that artifact; `--allow-debug-signing` is only for a
   local size / 16 KB check.

## 5. Monetization (optional, feature-gated)

```toml
[features]
ads = true
ad_provider = "admob"   # or "levelplay" (mutually exclusive)
billing = true
play_games = true

[android]
# With ads = true and ad_provider = "admob":
admob_app_id = "ca-app-pub-1234567890123456~1234567890"
# With ad_provider = "levelplay" instead:
levelplay_app_key = "0123456789abcdef"
# With play_games = true:
play_games_app_id = "123456789012"
```

Each id is required by its feature: a missing one fails the build with exit `1`
rather than falling back to Google's sample ids (which show test ads only).
For local verification, `--allow-debug-signing` also permits Google AdMob and
Play Games sample IDs. Store releases and LevelPlay still reject sample IDs.

Base builds contain **zero** SDK classes. Banners report their rendered
height (`height_px` via `decode_banner_reply`) so your HUD clears them
automatically. All service replies decode through typed Rust enums — see
`.agents/skills/mindpalace/references/play-services.md`.

## Collision broadphase limits

`CollisionWorld` uses 128-unit cells, 8,192 grid nodes and 1,024 collider slots.
Colliders touching more than 256 cells use a 64-slot overflow list. Queries
return stable-ID order without hot-loop allocation. Read
`GameApp::dropped_colliders()` after scene changes; nonzero means capacity was
exceeded and collision results may omit colliders. `mp sim`/`mp snap --json`
include `dropped_colliders` in diagnostics only when nonzero.
