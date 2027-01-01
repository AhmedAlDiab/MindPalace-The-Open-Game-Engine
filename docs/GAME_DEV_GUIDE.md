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
mp new tap-game --name "Tap Game" --template luau # compiled game with Luau gameplay
```

Every project gets short root instructions plus an on-demand
skill pack under `.agents/skills/mindpalace/`:

| Need | Read |
|---|---|
| Rust gameplay or Luau `mp.*` | `references/rust-api.md` |
| Scenes & UI | `references/scene-and-ui.md` |
| Audio & effects | `references/audio-and-fx.md` |
| Ads, billing, Play Games | `references/play-services.md` |
| Store release | `references/android-release.md` |

Rust games start from one import: `use mp_runtime::prelude::*;`

### Luau: start with a tap

`mp capabilities --json` lists CLI commands, not the script API. The `luau`
template generates a Cargo project with `[features] scripting = true`,
`[scripting] entry = "scripts/main.luau"` and a `script` field in `mp_host.json`.
Its core plugin embeds the entry with `include_str!` and registers `ScriptPlugin`
for the compiled runner and Android player. A manifest flag alone does not add
that plugin to an arbitrary game. Rebuild to ship edits. For a first experiment,
replace `tap-game/scripts/main.luau` with this module:

```luau
--!strict
local M = {}

function M.on_init(state: any)
    state.taps = 0
    state.badge = mp.ui_create_badge("tap_count", "Taps: 0")
end

function M.on_gesture(state: any, kind: string, x: number, y: number, _dx: number, _dy: number)
    if kind ~= "tap" then return end
    state.taps += 1
    if state.badge then
        mp.ui_text("tap_count", "Taps: " .. tostring(state.taps))
    end
    local player = mp.entity("player")
    if player then
        mp.set_tint(player, 1, 0.6, 0.2, 1)
        mp.tween_pos(player, x, y, 0.2)
    end
    mp.haptic("tick")
end

return M
```

```powershell
mp check tap-game --json
mp sim tap-game --ticks 600 --seed 42 --json
mp preview tap-game
```

Tap in preview. The example assumes canvas and world positions coincide and
uses one scene. An input-free simulation won't generate taps; supply a recorded
`--input` replay to exercise them. The compiled desktop preview can hot reload
scripts. Successful mid-play reload keeps `state`; use optional `on_reload(state)`
for pure migration, not world access. Don't rely on a device watching files.

#### Checking versus running

With scripting enabled, `mp check` first scans regular `.luau` files under
`scripts/`. Stage 1 checks `--!strict` on the first nonempty line, syntax,
forbidden APIs and literal `require` paths. It does **not** check types.
For type errors install the official `luau-analyze` 0.751 on `PATH` and check
the `script` stage's `luau_analyze` status. `not_installed` means Stage 1 only.
After a successful probe, analysis errors fail the check.

The CLI analyzes temporary copies with a typed local `mp` declaration and
maps errors back to the original files. It adapts common literal imports like
`require("lib/clock")` to resolve `scripts/lib/clock.luau` from the scripts
root, even in nested modules. Don't assume dynamic imports are understood.
No dummy binding runs in the VM and there is no embedded type checker.
Runtime `require` needs a host-configured filesystem `ScriptConfig.root_dir`;
the generated plugin uses the default `None`. Keep the starter self-contained.
Analyzing a module does not package it or make it loadable on Android.

#### Callback and value rules

Return a table of optional functions. On the first fixed update `on_init(state)`
runs once; gestures, UI events and `on_tick(state, dt)` follow in that order.
`on_gesture(state, kind, x, y, dx, dy)` receives the end point and displacement.
`on_ui(state, widget_id, kind)` receives a numeric widget ID and event name,
not a badge handle or the control's value. Keep `state` serializable for
snapshots. An `on_init` error halts ticks until reload; a gesture, UI, or
`on_tick` error aborts the rest of that tick, preserves the last good snapshot,
surfaces through `app.script_error()`, and attempts clean recovery on the next tick.
Defaults are a 16 MiB VM limit and a watchdog counting up to 1,000,000 Luau
interrupts per invocation, not a wall-clock timeout.

Call flat functions with a dot, not a colon. World operations require a scoped
app callback; using them at module load raises `MP_SCRIPT_NO_SCOPE`. Use
`mp.tick()`, `mp.dt()` (scaled world seconds) and `mp.utc_secs()` with no
arguments. Use `mp.rng()` or `mp.rng_range(min,max)` (inclusive integers) in
callbacks for the app's seeded stream, and `mp.sin(radians)`/`mp.cos(radians)`.
`mp.log(message)` buffers 64 records per VM, up to 256 bytes each, oldest dropped.

For the following ten groups, use actual UTF-8 strings, booleans and finite
numbers, not numeric strings or truthy substitutes. Values narrowed to `f32`
must stay finite. IDs and handles are integral numbers in `0..2^53-1` inclusive;
don't author larger IDs for scripts. Invalid new reads and creation return
`nil`; rejected writes return `false`. A queue accepting a command is not proof
that the target exists or the effect happened.

#### 1. Entities and prefabs

`mp.entity(name)` returns a numeric ID or `nil`; a number as `name` is converted
to a name, not looked up as an ID. `mp.pos(id)` and `mp.scale(id)` return two
optional numbers; `mp.rot(id)` returns optional radians. Use `mp.set_pos(id,x,y)`,
`mp.set_scale(id,sx,sy)` and `mp.set_rot(id,radians)` to change a live transform.
`mp.visible(id)` distinguishes hidden (`false`) from missing (`nil`);
`mp.set_visible(id,visible)` sets alpha to 1 or 0 on supported visuals.

`mp.spawn(prefab,x,y)` is a cold operation. It validates a scene prefab and
returns an unnamed runtime-owned copy's ID, replacing position but keeping
rotation and scale. Failure consumes no ID. Supported components are `Transform`,
`ShapeSdf`, `ScreenSpace`, `Collider2d`, `SpriteRenderer`, `NineSlice` and
`TextMsdf`. Frames and fonts must already be active. No asset loading, camera,
parent hierarchy, tilemap or custom material. The existing `mp.despawn(id)`
requires a live exact ID; it isn't restricted to script-created entities.

For example, merge this `prefabs` field into a scene:

```json
{"prefabs":{"orb":{"components":{"Transform":{},"ShapeSdf":{"shape":"circle","size":[24,24]}}}}}
```

Then, inside a callback:

```luau
local orb = mp.spawn("orb", 60, 80)
if orb then
    mp.set_tint(orb, 0.2, 0.8, 1, 1)
    mp.tween_pos(orb, 240, 80, 0.5)
end
```

#### 2. Sprite frames and tint

`mp.set_frame(id,frame)` selects a nonblank, valid frame in the sprite's
already loaded atlas. It doesn't switch atlases or read files. `mp.set_tint(id,r,g,b,a)`
replaces sprite color and `ShapeSdf` fill and border, not text or nine-slice
color. All four channels must be in `0..1`.

#### 3. Position tweens

`mp.tween_pos(id,x,y,seconds)` linearly retargets from the current transform in
scaled world time. Duration must be nonnegative; zero finishes on the next
positive motion step. Invalid interpolation, clock overflow or no free slot
can reject a start. The 256 slots are shared with native tweens; retargeting
reuses the entity's script slot. `mp.stop_tween(id)` cancels only its script
position tween without jumping to the endpoint or cancelling authored effects,
native tweens or timelines.

#### 4. Scene-local badges

`mp.ui_create_badge(name,label)` returns an optional numeric handle. Use a
unique name (1–32 bytes) and label of at most 96 bytes. A badge is an
input-transparent decoration, not a button. It consumes one of 256 widget slots
and one of 256 named-node slots, shared with authored UI; Text has a separate
128-entry table. `mp.ui_remove(handle)` removes only a live badge in the active
scene. Creation and removal discard stale queued writes to that name. A pushed
scene has separate badges; pop restores the previous ones. Reload or replacement
retires old handles.

#### 5. Named HUD writes

Pass a **name**, not an ID. Up to 256 pending entries coalesce by name and
operation, last value wins. `true` means queued. Names (1–32 bytes) and kinds
are matched when applying the queue; presentation drains even unmatched writes.

| Call | Target and value |
|---|---|
| `mp.ui_text(name,text)` | Button, Toggle, Badge or Text; UTF-8 string up to 96 bytes (longer strings return `false`) |
| `mp.ui_toggle(name,on)` | Toggle; boolean |
| `mp.ui_slider(name,value)` | Slider, ProgressBar, Gauge or RadialDial; finite number snapped to control settings |
| `mp.ui_color(name,r,g,b,a)` | Image only; each channel 0–1 (unknown or non-Image returns `false` and increments `dropped`) |
| `mp.ui_visible(name,visible)` | Named subtree or badge; strict boolean |
| `mp.ui_disabled(name,disabled)` | Boolean; affects buttons, toggles, sliders, scroll containers, radial dials, progress bars, gauges and badges in the subtree |

#### 6. Camera

`mp.camera_follow(id)` needs a resolvable finite world position.
`mp.camera_set_position(x,y)` clears follow. `mp.camera_set_zoom(zoom)` rejects
values outside the rig's configured limits (default 0.01–1024).
`mp.camera_shake(amount)` adds trauma in `0..1`. Camera changes are presentation,
not simulation snapshot state. Configure framing, smoothing and bounds in Rust.

#### 7. Live tiles

`mp.tile_get(id,col,row)` returns an optional **numeric** ASCII byte.
`mp.tile_set(id,col,row,ascii)` changes one existing cell, not the source JSON.
Use zero-based integer coordinates within that particular row; rows may be
ragged. Codes 32–126 must be in the legend, except implicit space/dot air.
No resizing. Collision queries and drawing use the live map immediately.

```luau
local map = mp.entity("board")
if map and mp.tile_get(map, 2, 0) == 87 then -- W
    mp.tile_set(map, 2, 0, 32) -- space
end
```

#### 8. Session storage

`mp.storage_set(key,value)` and `mp.storage_get(key)` take exactly two and one
strings respectively. Keys are 1–57 ASCII bytes from letters, digits, `_`, `-`
and `.`; no leading dot or `..`. The bridge adds `script.` automatically.
Values are UTF-8 strings up to 4096 bytes, including empty strings. Missing,
oversized or non-UTF-8 host values read as `nil`. Quota failure leaves old data
intact. The shared `MemoryStorage` defaults to 256 keys and 16 MiB total value
bytes across native and script keys; the native 1 MiB per-value limit does not
raise the script limit.

```luau
if mp.storage_set("level.last", "3") then
    state.lastLevel = mp.storage_get("level.last") -- native key: script.level.last
end
```

This is app-session RAM across scene and script reloads, **not** automatic
snapshot state or automatic persistence: `set/get` never perform host I/O.
For host persistence, use `mp.storage_save(key,value)`, `mp.storage_load(key)`,
`mp.storage_delete(key)`, and the exactly zero-argument `mp.storage_flush()`.
Flush does not turn earlier RAM-only `storage_set` calls into saves.
Their Boolean result means **queued**, not completed; a full 16-entry request
queue rejects work, and rejected save/delete restores the optimistic RAM value.
Flush also returns `false` when its bounded 64-entry unkeyed ownership ledger is
full. Poll later with `mp.storage_poll()` returning `(status, key, detail)`:
`written`, `value`, `missing`, `deleted`, `corrupted`, `bad_payload`, or `failed`
for keyed operations. A script-owned flush completes with `('flushed', '', nil)`
or `('failed', '', reason)`; unrelated host List/Flush completions are not exposed
to script polling. An empty poll returns three `nil`s. A successful browser
flush acknowledges localStorage access, not survival of a power loss.

Desktop preview and browser hosts hydrate the persisted namespace into RAM
before plugin registration or script initialization, without advancing a tick.
A missing namespace is empty; absent or deleted keys stay absent on restart.
Invalid/duplicate keys, vanished listed values, corruption, read/enumeration
errors and quota violations abort startup rather than exposing partial data
(the browser reports boot failure through its error overlay). This hydration is
not snapshot restoration. An unavailable browser storage accessor at startup
selects an empty nonpersistent RAM session; later storage errors do not silently
switch a persistent session to RAM. Default headless runs use isolated RAM and
perform no host storage I/O; `mp sim --storage-dir` explicitly opts into disk
and `--storage-seed` supplies deterministic inputs. Keep replay-relevant values
in `state` and provide identical inputs to each run.

**Memory-provider lifecycle.** With the existing memory constructors, the first
accepted non-Flush request (including List) snapshots the current RAM values and
limits into an independent provider retained for the app's lifetime. Script Save
and Delete make their optimistic RAM change before admission, so that change is
included in the initial snapshot. The provider then commits Save/Delete in FIFO
order before acknowledging them; reads, lists and quota checks observe those
commits, not later optimistic RAM edits. Later RAM writes, `clear()`, fresh or
cloned RAM replacements, and external completions neither update nor reset this
provider. Its captured limits remain in force even if replacement RAM has
different limits; start a new app for a new provider snapshot.

The lazy snapshot can add up to **16 MiB of value bytes**, plus key and collection
allocations, at canonical limits; custom limits can permit more. A Flush-only
memory session takes no snapshot; admitting and draining those requests is
allocation-free after app construction. Flush still does not persist RAM-only
edits.

Stock desktop and persistent browser hosts use
`GameApp::from_scene_with_external_storage` before registration/loading callbacks
to avoid this additional copy; the browser's RAM fallback keeps memory servicing.
Custom external hosts using older constructors still incur the lazy copy unless
they adopt the external constructor. That constructor installs prevalidated RAM
and marks external responsibility only: it performs no storage I/O or storage
validation and owns no provider. The caller must own and service the external
provider and deliver completions with `apply_storage_reply`. Accidental
`drain_memory_storage` calls leave its queued requests untouched, even after RAM
replacement; the marker is not a reset or a change to memory replacement
semantics.

#### 9. One-shot audio and haptics

- `mp.play_sfx(clip,gain?,pitch?,bus?)`: `clip` must be an exact `u32` number
  across all 1–4 argument forms. Only `gain` in the legacy 1–2 argument form
  still accepts numeric strings; in 3–4 argument calls all numeric options must
  be numbers. Finite gain clamps to 0–2 in both forms. Pitch must be 0.25–4.
- `mp.play_note(wave,hz,seconds,gain?,bus?)`: `sine`, `square`, `triangle`, `saw`
  or `noise`; 20–20000 Hz, 0.001–30 seconds, gain 0–1. Out-of-range values fail.
- Omit optional arguments or pass `nil`. Gain and SFX pitch default to 1;
  bus is `"sfx"` (default) or `"music"`. For example, `mp.play_sfx(0,0.8,1.25,"sfx")`
  and `mp.play_note("triangle",440,0.12,0.5,"music")`.

Both calls need an installed audio handle. Stock generated scripting supplies
no bank. To enable notes, add this method to the core `impl GamePlugin` with
`mp_runtime::prelude::*` in scope; add clips before sharing for sampled sound:

```rust
fn audio_bank(&self) -> Option<Arc<ClipBank>> {
    Some(ClipBank::new().into_shared())
}
```

An explicit empty bank suffices for synthesis. The compiled headless runner
uses a silent handle with a supplied bank. No handle or a full 256-command ring
returns `false`. `true` means queued, not audible: even a missing clip can queue
and play silence. The mixer has 32 voices. `mp.haptic(kind)` accepts `tick`,
`click`, `low_tick`, `thud` or `heavy_impact`. Never drive simulation or hashed
state from audio or haptic results.

#### 10. Scene requests

`mp.scene_load(path)` and `mp.scene_push(path)` take one string and require a
configured asset source. Use asset-root-relative slash paths such as
`"scenes/shop.scene.json"` (UTF-8, at most 1024 bytes, lowercase `.json`).
No absolute paths, empty components, `.` or `..` segments, colons, backslashes
or NUL. Filesystem containment is checked at request and commit. `mp.scene_pop()`
takes no arguments.

`true` means **accepted, not completed**. Push and pop reject pending scene
work, a push beyond depth 8 (including the active scene), or a pop at the base.
Push pauses the previous world; pop restores it. An accepted load supersedes
pending stack work or a previous load, restarts the outgoing transition and
replaces the stack only on successful swap at the transition midpoint. Issue
requests once per event, not every tick. Deferred file, validation or asset
failures leave the current world and paused stack intact; Rust hosts can read
`take_scene_error()`. The VM and `state` survive; `on_init` isn't a per-scene
hook. Re-resolve names after changes, even if numeric IDs repeat.

```luau
-- Inside a callback, request once; don't access shop entities here.
if not mp.scene_push("scenes/shop.scene.json") then
    mp.log("Shop request rejected")
end
```

**Allocation boundary.** Repeated ordinary transform, HUD, camera, tile and
storage-read calls can run without allocations after warm-up. This isn't a
blanket guarantee for scripts. Structural operations (spawn, despawn, badge
edits), storage writes, asset and scene work, growing frame strings, new Luau
strings and queue processing can allocate. Keep cold work out of tight loops.

### Camera, game feel and reusable entities

In Rust, configure the full rig through `app.camera_rig_mut()`. For example,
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
&mut FrameContext)`, recording into the shared `CommandList` (`LoadOp::Load`
unless the stage `clears_color()`); `FrameContext` carries `backend`, `cmd`,
`target`, `format`, `width`, `height`, `clear_this_pass`, and `clear_color`. `CameraView.rotation_rad`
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

On Android, `EngineShim` keeps game audio paused when external media is already
active at launch: on native readiness at launch, resume and window focus, it
checks `AudioManager.isMusicActive()` before requesting audio focus. While that
is true the host does not request audio focus, emits `FOCUS_LOSS`, and leaves
game audio paused (AAudio paused) instead of stealing playback. If audio focus
is not held, window focus schedules one delayed 250 ms recheck; it is not a
continuous monitor and does not guarantee audio resumes automatically whenever
external playback stops.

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
`request_storage(StorageRequest)` queues host persistence; Android uses EngineShim,
desktop uses FileStorage, and browser hosts use namespaced localStorage when
available at startup. All share the canonical 256-key, 1 MiB-per-value and
16 MiB-total-value-byte quotas (browser hex encoding does not double the decoded
byte budget). Replies update RAM through the host-only `apply_storage_reply`;
it does not invoke game callbacks inline. Never reapply a consumed reply.

Service one owned bounded request snapshot per host turn using
`take_storage_request_batch(limit)`, accounting for both
`storage_reply_slots_remaining()` and provider-queued completions. Both request
and reply capacities are 16. Full reply capacity defers requests in FIFO order
instead of dispatching work whose completion would be lost. Consumers can take
one `take_storage_reply_batch()` snapshot before handling its entries; consume
each already-applied reply once, with script polling reserved for script-owned
completions. The native reply APIs are general consumers, not an ownership
firewall: do not also drain replies intended for script polling. Work queued
by a later real game/script callback waits for the next host turn, not an
unbounded drain-until-empty loop. `dropped_storage_reply_count()` diagnoses
rejected replies if a host violates capacity accounting. Browser hosts pump once
per RAF, including frames with no fixed tick. Android flushes on lifecycle Pause.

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
3. (Recommended) Run the cross-OS audit before uploading:
   `mp verify-artifacts --apk <apk> --aab <aab> --expect-feature none`
   (and `mp verify-device --apk <apk> --test-back` on a connected device).
   Optional PowerShell scripts (`scripts/verify-release-artifacts.ps1`,
   `scripts/verify-16kb.ps1`, `scripts/verify-feature-gating.ps1`) remain in
   the repository for local Windows workflows.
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
For local verification, `--allow-debug-signing` (direct Gradle:
`-PmpAllowDebugSigning=true`) permits the Google AdMob, Play Games, and
LevelPlay (`85460dcd`) sample IDs. Store releases reject all three.

Base builds contain **zero** SDK classes. Banner `Shown` `height_px` from
`decode_ad_event` is the total occupied bottom-container height in physical
pixels, including the navigation/system bottom inset, not just the rendered
banner size. `PlayerHost` combines that height with the system bottom inset
using a `max` rather than adding them, and updates `app.safe_area()` when a
banner is `Shown`, so your HUD clears it automatically. Custom hosts and custom
HUDs must relayout whenever `height_px`, the safe area or surface geometry
changes, without adding the banner height a second time. All service replies
decode through typed Rust enums — see
`.agents/skills/mindpalace/references/play-services.md`.

Ads are explicit and opt-in through feature gating: with `ads` disabled (the
default), base builds carry no ad SDK dependencies or SDK manifest permissions.
The game owns consent order: on launch or session start, before the first ad
load, request consent info with `AdRequest::RequestConsent`, let UMP present
any required form, and drain `take_consent_event()` for the fresh typed
`ConsentReply::Status` after that request/form flow (not only an early pre-form
status). Load or show ads only when the latest `can_request_ads` is `true`; a
missing status, `false`, or an error keeps ads off until eligibility is
established. Expose `AdRequest::ShowPrivacyOptions` when
`privacy_options_required` is true. Neither startup nor the engine requests
consent automatically, and adapters do not enforce this gate at runtime. Ad
SDKs initialize lazily on the first explicit ad or banner load, and no ads load
or show on their own.

Distribution is project policy, not an engine-imposed store/channel check: keep
itch.io APKs and web builds ad-free by leaving the `ads` feature disabled for
those and other non-Google-Play builds, and use AdMob only on Google Play
builds. Do not describe Play SDK-enabled builds as offline, since enabled SDKs
add network dependencies and manifest permissions. The ad-free base default
does not configure child-directed or under-age treatment, content rating or
audience/declaration flags, and opting into `ads` sets none of them; a UMP
result does not confer compliance. Before shipping, review Play Console target
audience and declarations plus the applicable current Google Play Families,
consent, SDK and ad-treatment requirements for child and mixed audiences,
keeping ads off unless those checks and configuration are in place. Verify
current Play policies; this is not legal advice.

## Collision broadphase limits

`CollisionWorld` (in `mp_runtime`) uses 128-unit cells, 8,192 hash buckets,
8,192 grid entries and 1,024 collider slots. Colliders touching more than 256
cells use a 64-slot overflow list; overflow may also occur when the grid entry
capacity is exhausted. Queries return stable-ID order without hot-loop
allocation. Read `GameApp::dropped_colliders()` after scene changes; nonzero
means capacity was exceeded and collision results may omit colliders.
`mp sim`/`mp snap --json` include `dropped_colliders` in diagnostics only when
nonzero.

## Luau scripting hardening (`mp.storage_poll` and sandbox invariants)

- `mp.storage_poll()` drains one pending storage reply per call (returning `nil` when idle) with bounded payload handling and zero hot-loop allocations.
- `mp.rng_range(min, max)` enforces valid bounds and deterministic integer/float sampling.
- Script error paths, visibility rules, and allocation counters are enforced consistently across `mp_script` so release zero-allocation checks stay at `0 B` delta.

## v0.20.0 API reference

- **Keyboard input (`mp_runtime`):** `app.is_key_down(key)`, `app.is_key_just_pressed(key)`, and `app.keys_pressed()` (backed by `mp_web`'s `keydown`/`keyup`/`blur` queue in the browser).
- **Visibility & validation:** `Visible` ECS component for non-destructive hiding; `EMPTY_TEXT` and `ZERO_SCALE` emit non-fatal warnings rather than blocking validation.
- **Core ECS & RNG ergonomics:** `StableId` serde derives, `DeterministicRng::from_seed(seed)`, non-serde `app.register_runtime_component::<T>()`, singleton resources, single-component `GameApp` helpers, `GameApp::missed_name_lookups()`, `RigidBody2D::dynamic_body`/`static_body`, and `SpringConfig::validate`.
- **Overlays & pathfinding:** `OverlayState` (`set_overlay_text`, `show_banner`) and zero-allocation `TilemapGrid` + `GameApp::tilemap_astar`.
- **3D camera rigs & projection:** `Camera3DRig` plus `Camera3D::project_to_canvas` and `Camera3D::unproject_ray`.
- **Procedural audio & cue queue (`mp_audio`):** `AdsrEnvelope`, `tone_sweep`, and `noise_burst` 48 kHz stereo builders, plus bounded zero-alloc `AudioCueQueue`.
- **Web 3D hosts (`mp_web`):** `mp_web::{start_3d, start_hybrid_3d_with_setup, DrawList3D}` for multi-object WebGPU/WebGL2 hybrid 3D apps with device-recovery setup hooks.
- **Async Web render stages (`mp_runtime`, `mp_web`, `mp_render_2d`):** `GamePlugin::render_stage_async`, `mp_web::{start_2d_with_stage_async, start_3d_with_stage_async}`, and `Renderer2D::new_sync` for non-blocking browser GPU initialization.
- **Mouse delta, pointer lock & secondary pointer:** Per-tick `mouse_delta` and pointer-lock API across `mp_runtime`/`mp_web`/`mp_desktop` (with `Locked` → `Confined` fallback, focus-loss/Escape release), plus desktop right-click mapped to pointer ID `1` (`SECONDARY_POINTER_ID`).
- **Hybrid 3D scenes & ECS mutators (`mp_render_3d`, `mp_schema`, `mp_runtime`):** Deterministic 3rd-person `SpringArm3D` (orbit, shoulder offset, cover collision), optional `Mesh3D`/`Camera3D`/`Custom` JSON components (bounded), `with_component`/`update_component`/`ecs`/`mp_world` helpers, `CollisionWorld::rebuild_from_app`, and `ShapeSdf` `"rect"` alias.

## Wave 6–13 Runtime APIs & Cookbook Gotchas

- **Plugin setup & input ownership:** Perform asset loading and entity spawning in `GamePlugin::register` using scene paths relative to the asset source. Use `PointerOwnership` with explicit re-arming, `PRIMARY_POINTER_ID = 0`, `cursor_pos()`, `wheel_delta()`, `GamepadState`, and configurable Escape capture (`set_capture_escape` / `capture_escape`).
- **Core `GameApp` & rendering helpers:**
  - Entities & text: `GameApp::{set_visible, is_visible, set_component, set_text, spawn_prefab, particles_mut, measure_text, measure_text_with_font, is_headless}`.
  - UI & modals: `GameApp::{ui_widget_name, ui_widget_id, ui_open_modal, set_exclusive_modals, exclusive_modals, click_ui_widget}` and optional `UiThemeDef::font` for named UI fonts (falls back to `first_font()`).
  - Persistence & audio: `GameApp::{save_persistent, load_persistent, seek_music}` and `AudioHandle::play_music`.
  - Isometric & tilemap helpers: `IsoGrid` (`IsoProjection::{Diamond, Staggered}`, `tile_to_screen`, `screen_to_tile`, `iso_depth_key`, `for_each_in_square`, `for_each_in_radius`), `GameApp::{tile_at, set_tile, apply_y_sort}`, and `y_sort_depth`.
  - Physics, serialization & visuals: `mp_physics_2d::move_and_slide`, `RigidBody2D` `gravity_override`, `is_sensor`/`layer`/`ccd`/`sleeping` (`with_sensor`, `with_layer`, `with_ccd`, `wake`), `PhysicsWorld2D::{trigger_events, raycast_into, point_into, sweep_into, contacts_into}`, `PhysicsConfig::sleep_enabled`, `mp_core::serde_array`, `ShapeKind::{Ellipse, Hexagon}`, `SpriteOptions { additive, depth_hint }`, `cube_unit()`, textured particles via `EmitterSpec::with_atlas_frame` + `GameApp::resolve_atlas_frame`, explicit scene loading via `GameApp::from_scene_path_with_plugin`, and one-call headless screenshots via `mp_runner::snap_app`.
  - Gameplay, input, lifecycle & spatial audio: `PathFollower<N>`, `CooldownTimer`, `MovingPlatform` (`carry_rider`), `PlatformerFeel` (`apply_jump_cut`), `ActionMap` (`InputBinding`), `GameApp::{hit_test_entities_into, phase, previous_phase, ticks_in_phase, set_phase, is_playing, register_serialized_resource, snapshot_serialized_resources, restore_serialized_resources, set_music_looping}`, `MusicStream::{from_bytes, set_looping}`, `mp_audio::{compute_spatial_2d, compute_spatial_3d, AttenuationModel, SpatialAudioConfig, SpatialMix}`, and Luau `mp.keys_pressed()`.
- **Common gotchas:**
  - `hecs` 0.11 queries use `query::<(Entity, &T)>()` directly (not `.iter()` on entity-less tuples when you need the `Entity` handle).
  - Anchor HUD elements in `ScreenSpace` so camera pan/zoom never shifts them off-screen.
  - Pair baked `.atlas.rgba` runtime textures with their preview `.png` only during authoring; runtime loaders read `.rgba`.
  - Web crate vs lib name: the Cargo package is `mindpalace-web`, while the Rust library target is `mp_web`.
  - Never call `present_headless_ui` inside gameplay fixed-tick systems — use `styled_ui_for` for read-only snapshots/diagnostics.

## Wave 16 Runtime & 3D Helpers

- **Borrow-free touch copy & visibility groups (`mp_runtime`):** `GameApp::copy_touches_into(&mut [TouchEvent]) -> usize`, `EntityGroup(u16)`, `set_entity_group`, `entities_in_group_into`, and `set_group_visible`.
- **Zero-alloc scalar tweens & canvas coordinates (`mp_runtime`):** `Tween`, `TweenLoop` (`Once`, `Loop`, `PingPong`), `ScalarTweenPool<N>` (`tween_pool::TweenPool<N>`), and `CanvasSpace` (`world_to_canvas`, `canvas_to_world`, `size_to_canvas`, `size_to_world`).
- **Declarative physics bridge & 3D sweep (`mp_runtime`, `mp_core`, `mp_render_3d`):** `Physics2dBridge<B>` (`sync_scene_colliders`, `link_dynamic`, `write_back_transforms`) and `move_and_slide_3d` / `SlideResult3` (`X -> Z -> Y` axis-separated AABB resolution).
- **Headless desktop/runner ALSA opt-out:** `mindpalace-desktop` and `mindpalace-runner` gate `cpal`/ALSA behind default-on `desktop-cpal`; build with `--no-default-features` for headless Linux CI.

## Wave 17 Game-Feel, Drawable Textures, Localization & Input Helpers

- **Game-Feel & Accessibility Kit (`mp_runtime::feel` / `mp_runtime::prelude`):** `GameFeelConfig` (`reduced_motion`, `flash_intensity`, `max_hitstop_ticks`), volume-preserving `SquashSpring`, tick-locked `HitFlash`, decaying `Knockback`, and non-stacking `GameApp::request_hitstop_max(ticks)`.
- **2.5D Drop Shadows (`mp_runtime::grid::drop_shadow`):** `DropShadow` and `drop_shadow_for_height` deterministically shrink and fade elliptical ground shadows with height.
- **CPU-Writable Textures & Sprite Hit-Flash (`mp_render_2d`, `mp_schema`):** `DrawableTexture2D` (`1..=4096` RGBA8, zero `wgpu::`, dirty tracking, `clear`, `set_pixel`, `get_pixel`, `fill_rect`, `fill_circle`, `blit_rgba`) and `SpriteOptions::flash_color` (`[r, g, b, mix]`) wired into `QuadInstance::set_flash_color`.
- **Virtual Joystick & Buttons (`mp_mobile_kit`):** Zero-alloc `VirtualJoystick` (fixed/floating, deadzone-remapped unit vector) and 4-slot `ActionButtonCluster`.
- **Localization (`mp_runtime::locale`):** `StringTable` (`BTreeMap`-backed JSON loader, `tr`, `tr_plural`, `missing_keys`), exact CLDR 6-category Arabic `plural_category`, and placeholder-safe `pseudolocalize`.

## Wave 18 Web Audio, UI Wrapping & Procgen

- **Hybrid 3D Web Audio (`mp_web::hybrid`):** Mirrors `mp_web::host` with gesture-driven WebAudio unlock and per-frame `audio::pump_audio`.
- **Multi-line UI Text Wrapping (`mp_schema::widgets::TextDef`, `mp_runtime::ui`, `mp_runtime::font_access`):** Optional `TextDef::wrap: bool` (`skip_serializing_if = "is_false"`, `schemars(skip)`) renders multi-line word-wrapped text bounded and vertically clamped to the widget rect, and `GameApp::measure_paragraph_height(text, size, max_width, line_height) -> Option<(usize, f32)>`.
- **Auto-Tile & Seeded Noise (`mp_runtime::grid::procgen`):** Zero-alloc `BLOB47_COUNT`, `blob47_mask`, `blob47_tile_index`, `hash_grid_2d`, `value_noise_2d`, and `fbm_2d`.
