# Architecture

MindPalace is a workspace of small, single-purpose crates. The Android app is
a `cdylib`-only native library loaded by `GameActivity`; everything that is not
needed on device (windowing, CLI parsing, PNG codecs, bakers) is compiled out
of the Android target.

## Workspace crate map

All 21 workspace library/binary crates (plus 3 examples):

| Layer | Crate | Purpose |
|---|---|---|
| Core & Math | `crates/mp_core` | `FixedClock` (`FIXED_TIMESTEP_SECS = 1/60`), Xoshiro256++ `DeterministicRng`, `StableId`, color conversion, zero-alloc 2D/3D geometry |
| Platform & Assets | `crates/mp_platform` | Lifecycle vocabulary, `SafeAreaInsets`, `AssetSource`, platform service traits + locked JNI `MessageId` wire IDs (`0x0001–0x004E`, 61 assigned IDs) |
| Render | `crates/mp_render` | `GpuBackend` / `CommandList` abstraction, lazy `wgpu` adapter/device/queue (`GpuContext`), lifecycle-safe swapchain (`RenderManager`), `RenderPipeline` composition seam |
| Render / 2D | `crates/mp_render_2d` | 4-mode instanced quad pipeline (sprite / SDF / 9-slice / MSDF), atlases, MSDF fonts, zero-alloc `QuadBatch`, headless renderer; keeps `mp_render_2d::{UINode, UIStyle, LayoutEngine, compute_layout}` as thin re-exports of `mp_ui` |
| UI layout | `crates/mp_ui` | GPU-free `taffy` flexbox: `UINode`/`UIStyle` in physical pixels and the reusable `LayoutEngine` (cached, warmed layout allocates nothing) |
| Render / 3D | `crates/mp_render_3d` | Opt-in GLES3-safe 3D: `Camera3D`/`Camera3DRig`/`Mat4`, `MPM2` lit/skinned/morph meshes, Reverse-Z `TextureFormat::Depth32Float`, `1x`/`4x` MSAA (`MsaaTarget3D`), CSM shadows + 16 point/spot lights, `DrawList3D`, `Renderer3D`, zero-alloc uniforms |
| Audio | `crates/mp_audio` | 32-voice (`MAX_VOICES = 32`) lock-free mixer over an `rtrb` command ring; AAudio (Android) / `cpal` / null backends; latency clock, synth builders (`AdsrEnvelope`, `tone_sweep`, `noise_burst`), `AudioCueQueue`, 44.1→48 kHz resampler and game-thread OGG streaming via `lewton` |
| ECS | `crates/mp_ecs` | `hecs`-backed `MpWorld` with ascending `BTreeMap<StableId, Entity>` iteration |
| Schema | `crates/mp_schema` | Strict `deny_unknown_fields` scene JSON types, baked asset metadata, semantic validator, versioned schema URLs |
| Physics 2D | `crates/mp_physics_2d` | Opt-in deterministic zero-alloc 2D rigid-body solver (up to 512 bodies, 1,024 contacts) |
| Mobile kit | `crates/mp_mobile_kit` | Opt-in zero-alloc ad pacing, draft bags, FSRS review, ghost trails, and tutorial helpers |
| Scripting | `crates/mp_script` | Opt-in sandboxed Luau `--!strict` scripting runtime (`ScriptPlugin`, memory/instruction watchdogs, zero-alloc hot verbs) |
| Runtime | `crates/mp_runtime` | GPU-free deterministic `GameApp`: fixed stages, touch/keyboard ingestion, `SceneDiff` hot reload, canonical `state_hash`, `quads_into`, `UiTree` (`256`/`128`/`256`), `OverlayState`, `TilemapGrid`/`tilemap_astar`, `state_diff`, `--json` budgets, versioned saves and the UTC calendar |
| Runner | `crates/mp_runner` | Static host binary runner for compiled games (`sim`/`snap`/`preview`), enforcing the `0..5` exit-code contract |
| CLI | `crates/mp_cli` | The `mp` binary: full CLI surface, `mp mcp`, `mp serve`, `mp rewind`, `mp diff`, `mp budget`, `mp scene stats`, `mp script profile`, `mp bake * --inspect`, `mp build android|web`, `mp verify-artifacts|verify-device`, embedded `android/` shell templates, Skill Pack |
| Player host | `crates/mp_player_host` | Reusable Android host glue for audio, safe-area insets, Back handling, platform services, and styled UI (`PlayerHost`) |
| Player binary | `crates/mp_player` | Minimal `publish = false` `cdylib` and host binary running data-only projects from `mp_host.json` via `mp_player_host` |
| Web host | `crates/mp_web` | Browser `wasm32` bundle manifest, fetch, DOM/pointer/keyboard/audio bridges, portal bridge, and async `start_2d`/`start_3d`/`start_hybrid_3d_with_setup` hosts |
| Desktop | `crates/mp_desktop` | `winit` preview window (phone-frame viewport, pointer→touch mapping, `notify` hot reload, debug overlays) |
| Tools (host-only) | `crates/mp_tools` | PNG encoder/readback, pixel stats, JSON-schema export, MSDF font/atlas/`MPM2` mesh/Spine bakers & SHA-256 inspectors — never linked on Android |
| Android Host | `crates/mp_android` | `GameActivity` event pump, `AAssetManager` asset source, multi-touch/safe-area bridge, AAudio lifecycle, event-driven JNI bridge, feature-gated service adapters, desktop stub |
| Examples | `examples/m0_surface`, `examples/m2_arcade`, `examples/m4_hybrid_3d` | Lifecycle proof, 2D Star Sweeper flagship, hybrid 3D + 2D HUD |

## Determinism & `state_hash` Boundary

- Fixed `1/60 s` timestep (`FIXED_TIMESTEP_SECS`); the clock clamps accumulated
  time after stalls (`MAX_ACCUMULATED_FRAMES`).
- Xoshiro256++ seeded RNG (`DeterministicRng`); random choices do not depend
  on the wall clock or hash-map iteration order.
- `MpWorld` iterates entities in ascending `StableId` order (`BTreeMap`), so
  `ids()`, `iter()` and snapshots are deterministic. A raw
  `hecs::World::query()` still walks archetypes in storage order — game code
  that needs stable order goes through `MpWorld`.
- Physics and gameplay never depend on `SafeAreaInsets`; insets only affect UI
  layout and touch mapping.
- Canonical asset paths: the Android Gradle shell syncs the exact same asset
  tree into the APK, so host `mp sim`/`mp snap` and the device agree.
- The canonical `state_hash` is computed over a sorted, normalized state
  snapshot. With matching assets, ticks, seed and inputs, host and Android
  hashes agree for scenes that do not read live UTC (`utc_date()` or
  `daily_seed()`). For calendar-reading scenes, run `mp sim --date YYYY-MM-DD`
  with the UTC date observed on the device. All six locked hashes match across
  the 2×2 matrix of Rust `1.96.0`/`1.100.1` × debug/release (`24/24` checks via
  `scripts/verify-determinism-matrix.sh`), including Star Sweeper replay
  `ed1947465865795a` at 600 ticks with seed 42 and `test-input.json`.

`state_hash` covers canonical entity components and tick state. Host ad/consent
queues, state snapshots, resume latches, physical surface size and diagnostic
drop counters stay outside it. SDK callbacks and live UTC are external inputs;
record gameplay consequences as deterministic input when replay requires them.
The snapshot is a divergence signal, not a serialization of every host service.

## Render pipeline composition (M4)

On `FrameStatus::FormatChanged(format)`, hosts call `rebuild_for_format` on each
renderer before drawing again. The 2D and 3D pipeline adapters also reconcile
their format with `FrameContext::format` at draw entry, skipping that draw if
rebuilding fails. The renderers retain texture slots, shader source, meshes
and buffers. A rejected pipeline leaves its predecessor intact.
`create_texture_checked` waits for validation during initialization. The frame
path uses `create_texture` with synchronous dimension checks only.

Depth texture and view creation use a validation error scope. Its result is
polled without blocking on later draws. A pending candidate can be drawn before
validation finishes; pending validation therefore does not guarantee that the
candidate is valid. A reported validation error drops it and latches failure
for that size. This scope covers validation errors, not every possible GPU
failure. The 3D stage remembers a failed depth size until the target size changes.
The first stage still clears to `FrameContext::clear_color`. An overlay
leaves the existing colour untouched.

`RenderManager::render_frame_with_pipelines(&mut [&mut dyn RenderPipeline])`
acquires the swapchain texture once, creates **one** `CommandList` over
`GpuBackend` (backed by a single `wgpu::CommandEncoder`), and runs every pipeline
in slice order:

1. `record_pipeline_list` gives clear ownership only to a leading pipeline
   that declares it. Empty lists and a leading 2D pass receive an initial clear.
   `Renderer3D` clears colour only when `FrameContext::clear_this_pass` is true,
   always clears its Reverse-Z `TextureFormat::Depth32Float` target
   (`DEPTH_CLEAR_VALUE = 0.0`, `CompareFunc::Greater`), and draws lit,
   back-face-culled meshes (`cull_mode: Back`, `FrontFace::Ccw`) with optional
   `1x`/`4x` MSAA via `MsaaTarget3D`.
2. `RenderPipeline2D` (mp_render_2d adapter over `Renderer2D`) records its
   instanced quad pass with `LoadOp::Load` — the 2D HUD composites over the 3D
   frame without touching depth.

The headless path (`HeadlessRenderer::render_with`) mirrors this offscreen for
`mp snap` and the `m4_hybrid_3d --snapshot` PNG.

On `FrameStatus::DeviceLost`, the Android and desktop hosts drop resources
owned by the old device, rebuild the swapchain and GPU context, and re-upload
textures and pipelines without restarting the game simulation.

3D is GLES3-safe by construction: vertex/index/uniform buffers only, no storage
buffers or compute, `Features::empty()` under `downlevel_webgl2_defaults()`,
Reverse-Z `TextureFormat::Depth32Float` depth format, and `1x`/`4x` MSAA
(`MsaaTarget3D`). 2D-only games never link `mp_render_3d` (adds `0 KB`).

## 3D status (M12.1)

`mp_render_3d` stays opt-in: a 2D-only game adds `0 KB` for it and never links
the crate. It is GLES3-safe by construction (vertex/index/uniform buffers only,
Reverse-Z `TextureFormat::Depth32Float`, `1x`/`4x` MSAA via `MsaaTarget3D`,
`Features::empty()` under WebGL2 downlevel defaults) and renders both procedural
lit meshes and baked `MPM2` assets produced by `mp bake mesh` (glTF 2.0/GLB with
meshopt compression, LODs, skinning/morphs/animations, and KTX2/Basis textures,
plus `--legacy-mpm1`), alongside CSM directional shadows, up to 16 point/spot
lights, `Camera3DRig`, Web 3D (`start_3d`, `DrawList3D`), and declarative
`.scene3d.json` scenes.

The hybrid pattern is authoritative: one `CommandList` / `GpuBackend`
encoder, leading stage clears, a depth-tested 3D pass, then a 2D `LoadOp::Load`
HUD overlay.
`mp_render::capture_validation` plus `first_gpu_error`/`take_gpu_error` latch
uncaptured and validation errors so headless tests and hosts can assert them.
`CameraView::fit_design` keeps a fixed design space centered with letterbox or
pillarbox margins without shader or uniform changes.

Android release builds run `:app:verifyApk`, which rejects corrupt ELF
headers, truncated section headers, out-of-bounds `PT_LOAD` segments, exact
1 MiB truncations and missing `.so` entries under `lib/`. Release APKs may
target a single-ABI selection (`--abi arm64-v8a|x86_64`); `--aab` still
requires `--abi all`, and the base `arm64-v8a` APK ceiling remains
`< 5,000,000 B (~4.77 MiB)`.

## Browser / Wasm host

- **Backend selection**: The browser render manager creates its `wgpu` instance
  asynchronously. `auto` uses WebGPU detection with a WebGL2 fallback; forced
  `webgpu` or `webgl2` requests reject a mismatched adapter with a visible error
  instead of silently rendering on the other backend. Browser host options and
  the `mp_web.json` manifest both accept a `backend` field with values `"auto"`,
  `"webgpu"`, or `"webgl2"`. Unknown values are rejected, and a conflicting
  explicit option/manifest pair fails validation.
- **Storage startup and compatibility**: Browser persistence retains the legacy
  `mp_web:<sanitized project namespace>:<logical key>` localStorage keys and hex
  values, including the `script.` logical-key prefix. The portable storage core
  enforces 256 keys, 1 MiB per decoded value and 16 MiB total decoded value bytes.
  Before app construction and any registration/init callback, the host hydrates
  a sorted, fully validated RAM candidate without ticking. Missing namespaces
  are empty and deleted keys do not reappear. An unavailable startup accessor
  selects an empty nonpersistent RAM session. Enumeration/read failures,
  disappeared listed entries, invalid/duplicate keys, corrupt hex and quota
  violations instead fail startup visibly through the boot error overlay;
  persistent sessions never silently fall back to RAM after a later error.
- **Bounded storage turns**: Both browser loops pump one owned request/completion
  snapshot per RAF, even with zero fixed ticks. Requests and app replies each
  have 16 slots; queued provider replies reserve capacity before dispatch, so
  full reply queues defer FIFO work rather than lose completions. Applying a
  reply updates RAM but invokes no callback inline; follow-up requests from
  later callbacks wait for the next turn. Script flush completion ownership is
  recorded separately from unrelated host List/Flush requests. The hybrid 3D
  browser host shares the same fixed-timestep `GameApp` loop, bounded storage
  turn pump, `visibilitychange`/`pagehide`/`beforeunload` flush listeners, and
  optional `#[cfg(feature = "scripting")]` Luau initialization (after pre-boot
  storage hydration) as the 2D host; scriptless Rust-only hybrid scenes keep
  zero scripting overhead.
- **Persistence limits**: localStorage `Flush` acknowledges access, not OS-level
  power-loss durability. Storage handles are reacquired per operation. A fresh
  namespace inventory validates quotas before writes, but inventory plus write
  is not atomic across tabs; concurrent writers require external coordination
  for a shared quota guarantee. Desktop/browser storage is not covered by the
  Android implementation's encryption guarantee.
- **Baseline 3D capabilities**: Before creating the hybrid 3D pipeline or
  rebuilding it for a new surface format, the host validates that the chosen
  colour format supports render attachment and the requested sample count (`1`
  or `4`), that alpha blending is supported when enabled, and that Reverse-Z
  `TextureFormat::Depth32Float` supports render attachment and that sample count.
  A textured pipeline additionally requires `TEXTURE_BINDING` and `FILTERABLE`
  on `Rgba8UnormSrgb`. `sample_count == 4` uses the offscreen multisampled
  colour target and resolve path (`MsaaTarget3D`); unsupported sample counts
  (such as `2`) are rejected visibly. Unsupported combinations fail visibly
  instead of leaving a blank canvas.
- **Async construction and format rebuilds**: 3D pipeline creation awaits shader
  diagnostics. Format rebuilds are transactional: a candidate pipeline and its
  bind groups are built before live state is replaced, so a rejected format
  keeps the previous pipeline, uniforms, depth target, and texture bindings and
  reports the failed format. Browser hosts await the async rebuild before
  drawing; the WASM build performs no blocking format rebuild.
- **Hybrid 3D draw order**: The 3D stage owns the colour clear for each frame
  and draws its depth-tested mesh first. The 2D HUD then records with
  `LoadOp::Load`, compositing over the 3D image without touching depth.
- **Device recovery**: On surface loss, device loss, or a missing device, the
  browser hybrid host rebuilds every device-owned resource asynchronously — the
  render manager, both renderers, and the font texture and slot — while
  application callback state survives replacement.
- **Qualification**: Native and WASM compile checks do not claim browser pixel
  correctness. Real Chromium WebGPU/WebGL2 pixel qualification is a separate CI
  gate.

## Visual polish, styled UI and audio ergonomics (M7)

- **SDF extensions** (`mp_render_2d`): the 160-byte `QuadInstance` gained
  ring/arc shapes (`flags.z` sub-shape selector) and same-pass soft drop
  shadows (strength in `params.w`, feather/offset in `corner_radii.yzw`,
  tinted by the border colour) with zero visual change for legacy quads.
  MSDF layout (`layout_text_opts_into`) adds word wrap with a
  character-break fallback, `...` truncation and shrink-to-fit down to a
  minimum scale, returning compact metrics for diagnostics.
- **Styled UI renderer** (`mp_runtime::ui`): `UiTheme` (dark/light defaults,
  sparse JSON overrides) drives a zero-allocation renderer emitting ordered
  Base / per-`ScrollContainer` scissored / Overlay passes — buttons,
  toggles, sliders, scroll containers and MSDF text with auto-fit labels.
  Stacked modals (depth 6, LIFO Back), non-blocking toasts and a tutorial
  spotlight complete the overlay layer. Scroll offsets are applied
  identically to rendering and hit-testing. The same passes render on
  Android (`mp_player_host`), desktop preview (`mp_desktop`) and headless
  `mp snap`, which also reports text-first diagnostics in `--json`.
- **Auto-wired effects**: scene `tweens`, `particle_emitters`,
  `transitions` and `flipbooks` are stepped inside the 60 Hz tick and
  emitted from `GameApp::quads_into`; empty definitions are inert, so
  scenes without effects keep identical hashes. `GameApp::step` runs
  world FX after `PostUpdate` using the latched world dt; transitions use
  unscaled dt. World FX are skipped entirely during freeze, retaining bursts.
- **Audio buses & WAV**: `AudioBus::{Sfx, Music}` with per-bus ramped
  gain/mute (stored gain survives muting), per-voice pitch, and a
  dependency-free PCM16/float32 WAV decoder producing 48 kHz stereo clips.

## Agent reports, audio streaming and saves (M9)

- **Summary-first machine output** (`mp_runtime::{json_budget, state_diff}`):
  `json_budget::enforce(value, verbose)` caps stdout at 32 KB, and `mp snap`
  reports its `ui` block as a summary (`widget_count`, `problem_count`, first
  few problems) unless `--verbose` is passed. `state_diff` compares two
  canonical snapshots field by field, reporting the first `limit` divergences so
  `mp diff` exits `3` with a few hundred bytes instead of two full state dumps.
  `mp schema digest` prints a compact, name-sorted component/field digest
  (`schema_digest`) with stable type tokens.
- **Latency-aware audio and OGG streaming** (`mp_audio::{clock, resample, ogg,
  stream}`): `AudioClock` tracks rendered frames, device buffer latency
  (`AAudioStream_getBufferSizeInFrames`, falling back to two bursts) and a
  calibration offset, so `audible_time_us()` follows what the player hears; a
  positive offset means the device is late and moves audible time earlier. The
  mixer pulls from a lock-free `rtrb` ring (`StreamSink::pull`, 0 allocations).
  `MusicStream::pump(budget)` runs on the game thread with `lewton`, retaining
  its source buffer and a mid-packet cursor so a partial pump never drops
  samples; `MusicStage` drives it from the 60 Hz tick.
  Returning a stream feed restores ownership even if the command queue is full;
  a shared discard boundary prevents the old tail from playing and preserves
  the original decode error when opening a replacement fails. The mixer reads
  that boundary once per callback, so a newly published stop takes effect by
  the next callback.
- **Tactile primitives**: `HapticPrimitive` rides the two-byte
  `MessageId::HAPTIC_PRIMITIVE (0x000F)` wire so a game asks for a *feel*
  (`Tick`, `Click`, `Thud`, `HeavyImpact`, …) instead of a duration; the Android
  shim maps it onto `VibrationEffect.Composition` (API 30+) with a one-shot
  fallback.
- **Capsule / line primitives** (`mp_render_2d::capsule`): a stadium SDF
  (`QUAD_SDF_SHAPE_CAPSULE`) that resolves from `uv_min_max.x` (outer half
  length) and `corner_radii.x` (cap radius). `capsule_glow` pre-pads the model
  matrix so the halo lives inside the quad, and the shader composites that halo
  from `corner_radii.y` on the capsule branch; `QuadInstance` is still 160 B.
- **UI images and versioned saves** (`mp_runtime::ui::image`, `mp_runtime::save`):
  `WidgetDef::Image` draws one baked atlas frame, resolved by the single shared
  `ui_tree_for(app)` builder used by every host; `VersionedSave<T>` stamps a
  format version beside its payload so an old slot is rejected rather than
  misread. `Snapshot`/`SnapshotEntity` deserialize so a dumped state can be
  inspected and compared with `mp diff`; they are an inspection format, not an
  automatic `GameApp` replay.

## Zero-allocation hot loops

18 integration suites run 31 tests with a counting `#[global_allocator]`
(36/36 suite runs across Rust `1.96.0` and `1.100.1`). They observed zero Rust
heap allocations in the measured warmed paths, including motion
(`zero_allocation_motion`), collision (`zero_allocation_collision`), grid paths
(`zero_allocation_grid`), 3D math/culling (`mp_core/zero_allocation_3d`),
renderer resource reuse (`mp_render/zero_allocation`), 3D Phase 3A paths
(`mp_render_3d/zero_allocation_phase3a`), UI capacity (`ui_capacity_zero_alloc`),
physics world stepping, mobile-kit helpers, and Luau scripting
(`mp_script/zero_allocation` and `mp_script/verb_allocations`). These tests do
not measure allocations during rendering or on the GPU.

The tests also cover 100 audio mixer callbacks (incl. pitched bus voices and
bus gain/mute ramps), a warmed `StreamSink::pull` while `MusicStream` refills
the ring (`zero_allocation_stream`), 2,000-quad warmed
`QuadBatch::build` ×100 (incl. ring/arc/shadow and capsule constructors), 2,000 fixed runtime ticks + `quads_into`, 600 Star
Sweeper ticks + `quads_into`, 1,000 per-frame 3D uniform constructions,
120 warmed styled-UI frames (layout + touch + scroll + modal stack +
toasts + spotlight + 3-pass emission + MSDF wrap/auto-fit + image quads in
`zero_allocation_ui`), auto-wired FX over 120 ticks, warmed `PhysicsWorld2D::step`
iterations (`mp_physics_2d`), mobile-kit pacing, FSRS, ghost-trail and
tutorial helpers (`mp_mobile_kit`), grid search, graph, pulse and polyomino
paths (`zero_allocation_grid`), and 600 Luau script ticks (`mp_script`, 0 Rust
heap allocations with 0 B net Lua heap growth).

`mp_ui::LayoutEngine` owns one `TaffyTree`. A frame whose styles, viewport and
insets did not change returns the cached rectangles; `taffy` allocates a few
small vectors per flex container when the solver does run, so the cache is what
keeps the HUD hot path at zero allocations.
Audio callbacks only set atomics / push into the `rtrb` ring; the AAudio
callback never calls `AAudioStream_close`.

## Android lifecycle model

- `GpuContext` (adapter/device/queue) is created once and **retained across
  surface teardown**; lock/unlock destroys and recreates only the
  `wgpu::Surface` (verified 50/50 cycles with constant PID).
- `activity_paused` and `window_focused` are tracked separately; a
  notification-shade `LostFocus` pauses simulation + AAudio, and audio resumes
  only through `Game::can_resume_audio()` with polite `AudioFocus`
  re-acquisition (never stealing media apps' focus).
  AAudio close logs stop-request failure separately from stop-wait timeout or
  failure, then closes the stream while retaining callback state through close.
- The event-driven JNI bridge (`android_on_create` + `RegisterNatives` into a
  session router) delivers events to the game thread at tick start. Atomic
  signals hold pending Back and the latest audio focus state. Storage replies
  and the 256-slot SDK queue take turns when both have work.
- AAudio checks the negotiated output before playback. It closes streams
  without float stereo PCM or a positive sample rate and retries a failed
  exclusive open in shared mode.
- Preview debug overlays (`safe-area`, `collisions`, `fps`, `ui`) draw as
  zero-allocation quads from `mp_desktop::overlay`; `F1`–`F4` toggle them,
  `Space` pauses and `Period` steps one tick.
- Desktop preview resume restores a missing window surface and rebuilds its
  graphics resources, preserving the last valid shader across suspension.

## Published crates & docs.rs

20 workspace crates are configured for publication to `crates.io` under the
`mindpalace-*` package prefix in strict topological dependency order (zero
cycles across normal, build, target-gated, and dev dependencies;
`mindpalace-render-2d` precedes `mindpalace-render-3d` because of the latter's
dev-dependency). Source directories stay `crates/mp_*`, all 19 library crates
keep `[lib] name = "mp_*"` (so Rust code imports `use mp_*::*;`), and
`mindpalace-cli` keeps `[[bin]] name = "mp"`:

1. Layer 0: `mindpalace-core` (`mp_core`), `mindpalace-platform` (`mp_platform`), `mindpalace-audio` (`mp_audio`), `mindpalace-schema` (`mp_schema`)
2. Layer 1: `mindpalace-ecs` (`mp_ecs`), `mindpalace-physics-2d` (`mp_physics_2d`), `mindpalace-render` (`mp_render`), `mindpalace-ui` (`mp_ui`), `mindpalace-tools` (`mp_tools`)
3. Layer 2: `mindpalace-render-2d` (`mp_render_2d`)
4. Layer 3: `mindpalace-render-3d` (`mp_render_3d`), `mindpalace-runtime` (`mp_runtime`)
5. Layer 4: `mindpalace-android` (`mp_android`), `mindpalace-desktop` (`mp_desktop`), `mindpalace-mobile-kit` (`mp_mobile_kit`), `mindpalace-script` (`mp_script`)
6. Layer 5: `mindpalace-player-host` (`mp_player_host`), `mindpalace-runner` (`mp_runner`), `mindpalace-web` (`mp_web`)
7. Layer 6: `mindpalace-cli` (binary-only `mp` CLI)

Four internal/example members set `publish = false`: `mp_player`,
`m0_surface`, `m2_arcade`, and `m4_hybrid_3d`.

- **Lean tarballs & READMEs:** Every publishable crate uses an explicit
  `include` allowlist (`Cargo.toml`, `README.md`, `src/**/*`, plus `build.rs`
  for `mindpalace-audio`/`mindpalace-cli` and `templates/**/*` for
  `mindpalace-cli`) and ships a self-contained `crates/<crate>/README.md` with
  `Cargo.toml` dependency snippets and the `use mp_*::*;` import note.
- **`docs.rs` policy:** All 19 publishable library crates enforce
  `#![deny(missing_docs)]` (with surgical `#[allow(missing_docs)]` only on
  `schemars 0.8` enum variants and `$ref`/`Option` fields whose generated
  JSON Schema shape is locked) and pin `rustdoc-args = ["--cfg", "docsrs"]`.
  17 library crates document with `all-features = true`. `mindpalace-android`
  sets `features = ["admob", "play-billing", "play-games"]` (never
  `all-features`, because `admob` and `levelplay` are mutually exclusive).
  `mindpalace-web` sets `default-target = "wasm32-unknown-unknown"` and omits
  `scripting` on docs.rs because Luau wasm compilation requires `wasi-sdk`.
- **CI & release parity:** CI runs docs.rs-equivalent rustdoc checks,
  `scripts/publish-crates.sh --dry-run`, and non-blocking pre-publish
  `scripts/publish-crates.sh --check-parity`. Tagged releases (`refs/tags/v*`)
  publish in topological order via `scripts/publish-crates.sh --publish` and
  gate release finalization on `scripts/publish-crates.sh --check-parity --strict`.
