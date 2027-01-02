# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Hybrid web host parity (`mp_web`):** Shared the portable browser loop, script initializer, and bounded storage turn pump (`host_loop.rs`, `host_storage.rs`) plus RAII `visibilitychange`/`pagehide`/`beforeunload` flush listeners (`lifecycle_flush.rs`) across both 2D and hybrid 3D browser hosts, wiring fixed-timestep `GameApp` ticking, hybrid RAF storage request/reply pumping with origin isolation, and opt-in `#[cfg(feature = "scripting")]` Luau initialization after pre-boot storage hydration while preserving zero scripting overhead for Rust-only hybrid scenes.
- **Replay and query diagnostics:** Documented touch-free hover replay events (with optional `timestamp_us`) and the shared whitespace query grammar, including stable `#id` targets and finite non-negative `min_gap:N` thresholds.
- **Luau scripting, input, UI, and playtest APIs (`mp_script`, `mp_runtime`, `mp_cli`, `mp_runner`):** Hardened Luau bridge calls so verb callbacks return booleans or optional handles and malformed arguments raise `MP_SCRIPT_BAD_ARG`/`MP_SCRIPT_BRIDGE_ERROR` errors naming the verb and argument, reserving `MP_SCRIPT_NO_SCOPE` for genuinely unscoped calls. Added `mp.keys_just_pressed()` plus ordered key down/up `KeyEvent` transitions with sub-tick taps preserved until tick end; `mp.ui_get_text()` and `GameApp::ui_get_text`/`ui_has_widget`/`ui_widget_exists` lookups covering all authored widget kinds, live badges, and pending mutations with byte-exact names; drag/tap handling that never converts a drag into a tap after crossing the drag threshold while sub-threshold releases still tap; and modal support for exclusive switching (`set_exclusive_modals`), layout/hit-test refresh on open/close, and scroll-offset isolation inside modal subtrees. Added `mp.legend_add`/`GameApp::tilemap_set_legend` (printable ASCII except space and dot, frames require an atlas, existing color/tag metadata preserved) and `mp.playtest_state`/`set_playtest_state` accepting `progress`, `won`, `lost`, `playing`, `awaiting_input`, and `paused` while rejecting unknown states and non-finite metrics, with `playtest_progress`/`playtest_metric` and playtest `progress`/`score` JSON reporting; scene-input resets clear the playtest metrics.
- **CLI, playtest, and preview parity (`mp_cli`, `mp_runner`, `mp_tools`):** `mp scene stats` resolves asset references relative to the scene directory for nested and standalone scenes; `mp snap --matrix` supports `--profile desktop|mobile` (overriding `[ui] target`), applies `--input` replays, honors finite non-negative `[ui] min_touch_dp` (default `48`), audits `desktop_16_9` without banner for desktop and forwards other profiles as Cargo profiles, and reports `profile_count`/`violation_count` in JSON; `mp check` preserves failing matrix counts and aggregates matrix violations into `ui_problems` once; `mp playtest --non-spatial` skips spatial tracking (`tracked_entity: null`), uses `playtest_progress()` and otherwise compares entities, `script_state`, and resources while ignoring clock fields and raw `state_hash`, emitting `stuck_kind: "no_progress"`; `mp script run` accepts `--input` and `--logs-max` (first N lines, `total_logs`/`logs_truncated`, 32 KiB non-verbose JSON) with CLI → replay → manifest → 0 seed and replay → manifest → deterministic date precedence; `mp doctor` prefers sibling `javac` next to resolved `java`; and `mp preview --bind <IP>` activates HTTP preview (conflicting with `--lan`), defaults to loopback, and prints the actual bound port (port `0` reports the OS-selected port) plus IPv6-safe URLs.
- **Headless storage & `--probe` on `mp sim`, filmstrip/GIF `--input` parity, and Wave 9 tests (`mp_cli`, `mp_runner`, `mp_script`):** Added `--probe`, `--storage-dir <dir>`, repeatable `--storage-seed <key=value>`, and `--dump-storage` to `mp sim` and the compiled `mp_runner` host (loading sorted slot files before tick 0, draining `StorageRequest::Save`/`Delete` atomically back to `--storage-dir`, and emitting `"probe"`/`"storage"` in JSON only when requested); allowed `--input <file>` with `mp snap --filmstrip` and `--gif` (forwarding through `mp_runner::filmstrip` and replaying script `seed`/`date` and events across captured frames); and added behavioral tests for `mp sim --storage-dir` persistence, `filmstrip --input` replay, and Luau `mp.set_border`/`set_corner_radius`/`set_alpha`/`pick`/`bounds`.
- **Wave 3 ergonomics & tooling (`mp_runtime`, `mp_audio`, `mp_script`, `mp_runner`, `mp_cli`):** Added `GameApp::atlas_frame_size`, `ClipBank::add_named` / `ClipBank::clip_id`, `GamePlugin::probe` with `sim --probe`, `GameApp::add_fixed_system_boxed`, `mp_runner::host::run_with`, Luau `mp.set_border` / `mp.set_corner_radius` / `mp.set_alpha` / `mp.pick` / `mp.bounds` (with `GameApp::set_shape_border`, `set_shape_corner_radius`, `set_alpha`, `entity_bounds`), entity-aware `.scene.json` diffing in `mp diff` (`scene_diff.rs`), playtest `--from <snapshot>` restore counts (`restored_entities`, `skipped_entities`, `skipped_components`), and `#[cfg(unix)]` writable-dir checking for headless `XDG_RUNTIME_DIR` isolation.
- **Wave 2 runtime, core, render & CLI hardening (`mp_runtime`, `mp_schema`, `mp_audio`, `mp_core`, `mp_ecs`, `mp_render`, `mp_render_2d`, `mp_cli`):** Added `mp_schema::MAX_FLIPBOOKS` (`32`) with `TOO_MANY_FLIPBOOKS` validation and `mp explain` entry; added `GameApp::tilemap_tag_at` / `tilemap_def_at` for solid and non-solid cells; added `PendingStorage::dropped`; added `TextMsdf::color` tweening; raised `MAX_HIT_TARGETS` to `MAX_UI_WIDGETS` (`256`); counted derived-event overflows in `AudioTrace::record_command`; made `request_scene_swap` idempotent during `TransitionState::Out`; treated `cpal::ErrorKind::Xrun` as recoverable on desktop audio; derived `bvh3::MAX_TREE_DEPTH` from `TRAVERSAL_STACK_CAP - 3` with checked `u32` indices; saturated HDR `+inf` to `255` and `-inf` to `0` (`NaN` to `0`); clamped `push_dashed_arc` dashes to `MAX_DASHES` (`1024`); called `debug_assert_consistent()` in `mp_ecs` `len()`/`ids()`; restricted flat `stage_guard` fallback to single skips; and reused `mp_player_host::android_entry!` in `--template 3d`.
- **Scene-vs-font glyph coverage & multi-scene validation (`mp_cli`):** Added `MISSING_GLYPH` validation across UI widget text/labels (`Text.text`, `Button.label`, `Toggle.label`, `Badge.label`) against resolved `.msdf.json` fonts (documented in `mp explain MISSING_GLYPH`), and deterministic project-wide discovery/validation of every `*.scene.json` and `*.scene3d.json` during `mp validate <project_dir>` and `mp check <project_dir>` (excluding build/cache/golden dirs and failing closed if any secondary scene is invalid).

### Fixed
- **UI disabled-state latch, modal overlay layout, and live `mp snap --expect-text` (`mp_ui`, `mp_runtime`, `mp_cli`, `mp_runner`):** Cleared in-flight `button.pressed`, `scroll.dragging`, `scroll.velocity`, and active `drag` latches when disabling widgets so re-enabling cannot fire stale clicks or drags; added `UINode::overlay` / `with_overlay` so nested modals lay out as viewport-anchored overlays without displacing flex siblings or entering grid `flex_grow`, and routed open-modal checks through `UiTree::active_modal_entry` so hidden modals emit zero overlay quads and accept zero hit-test input; and loaded `scripts/main.luau` during `mp snap --tick > 0` on standalone scripting projects while prioritizing pending/live UI mutations and empty text nodes without letting non-label panels shadow `TextMsdf` entities.
- **Luau instruction-budget watchdog safety (`mp_script`):** Guarded the raw interrupt callback with `lua_checkstack` to avoid stack-overflow assertions under deep recursion; copied bridge error `CString` messages into a plain stack buffer and dropped them before calling `lua_pushlstring`/`lua_error` so no `Drop` value remains live across FFI; and recorded `last_tick_instructions` and `last_tick_had_error` when `on_init` fails on budget exhaustion.
- **WebGPU/WebGL2 sRGB color-space parity & 2D render hygiene (`mp_render`, `mp_render_2d`, `mp_render_3d`, `mp_web`):** Added deterministic zero-allocation sRGB <-> linear helpers and format-aware clear resolution (`color_space.rs`, `TextureFormat::needs_srgb_encode`) wired into `WgpuBackend` pass encoding so authored colors (e.g. `#36333F`, `#E8C170`, `#1B1E2B`) match native `mp snap` across sRGB and non-sRGB (`Rgba8Unorm`/`Bgra8Unorm`) targets without double-gamma darkening; extended non-sRGB fragment sRGB encoding to custom 2D materials and 3D shaders (`DEFAULT_3D_SHADER`, `DEFAULT_3D_TEXTURED_SHADER`, `LIT_SINGLE_WGSL`, `LIT_INSTANCED_WGSL`, `LIT_SKINNED_WGSL`); hardened 2D renderer hygiene (flush deferred handles before empty/zero-viewport returns, guard non-finite/zero viewports, defer mid-frame texture slot bind-group destruction, clear `QuadBatch` draw ranges on `clear()`, unwind partial GPU handles in `Material2dPipeline`, avoid resize panics in `RevealMaskPass`, roll back partial web texture registrations on failure, and clear stale batches on `RenderHost::rebuild`).
- **`mp preview` atomic-rebuild freshness, cache headers, and path containment (`mp_cli`):** Re-resolved the web bundle root directory per request (`resolve_web_root_path`) so atomic file overwrites and directory swaps serve updated bytes immediately without restarting; emitted `Cache-Control: no-store, no-cache, must-revalidate` and `Pragma: no-cache` without `ETag`/`304`, added `Allow: GET, HEAD` on `405 Method Not Allowed`, added `.ico`/`.mp3`/`.txt` MIME types, and verified encoded traversal, backslash, null-byte, and escaping symlink rejection.
- **Web lifecycle flush hardening (`mp_web`):** Extracted portable `LifecycleFlushCore` with severity-preserving deferral (`Unload > Hidden > None`) so `visibilitychange` (hidden -> visible -> hidden cycles), bfcache `pagehide`, and `beforeunload` events under `RefCell` borrow contention drain cleanly on the next RAF turn without dropping pending writes, downgrading unload flushes, triggering redundant flushes when clean, or crashing the RAF loop on storage flush errors; logged sync flush errors in `host_storage.rs` and added host-testable lifecycle unit coverage including unavailable-storage RAM fallback.
- **Storage startup and host turns:** Hydrate desktop/browser saves before registration and initialization without advancing simulation time; reject invalid or over-quota namespaces before exposing partial state. Bound storage request/completion snapshots with reply backpressure, defer callback-queued work to the next host turn, and preserve script-owned flush completions alongside host List/Flush traffic. Browser storage retains its namespaced hex format with canonical decoded-byte quotas; unavailable startup storage selects isolated RAM, while hydration failures remain visible. Clarified RAM-only verbs, asynchronous flush acceptance, default headless isolation and browser durability/cross-tab limits.
- **Inline web modules and URL scanning:** Resolve bindgen leaf modules in single-file/playable bundles, reject executable HTTP(S) URLs in leaves and quoted protocol-relative URLs in both original glue and leaves, conservatively reject ambiguous statement-keyword and restricted-label slash contexts, and retain attribution comments, nested JavaScript templates, Rust LF-only semantics, and CSS slash/URL values.
- **Font, text, and committed visibility diagnostics:** Resolve UI and entity fonts consistently, report nonzero `missing_text_fonts` and `dropped_labels` even without a HUD, and handle empty text without phantom bounds. Reject labels over 96 UTF-8 bytes without replacing queued values. Visibility lookups report last-presented authored/ancestor/modal and live-badge state rather than pending writes; spatial queries follow emitted geometry instead of stale or transparent bounds.
- **Web subprocesses and packaging:** Remove host library/pkg-config paths and generic Rust flags per web Cargo/bindgen command without changing the parent environment or target-specific scripting flags. Missing, unlaunchable, and mismatched bindgen diagnostics recommend the exact project-resolved locked install command. Single-file/playable HTML embeds deterministic gzip WASM, inflates it with native browser `DecompressionStream('gzip')` for both initialization and fetch, and reports missing support or decompression failure through the boot overlay. Validation bounds expansion to 64 MiB, rejects corrupt gzip and compressed WASI imports, and still accepts magic-identified legacy raw v1 bundles.
- **Bounded doctor GPU probe and scaffold names:** Isolate GPU initialization in a child process with a ten-second timeout, bounded file-backed JSON output, and cleanup on failure. Normalize all-uppercase identifier runs (`FARSHORE` → `Farshore`, `IRON_GATE` → `IronGate`) while preserving mixed-case interiors (`myGame` → `MyGame`, `XMLParser` unchanged) and valid keyword/digit fallbacks. Query syntax errors now list the actual unary/binary predicates and threshold constraints without changing unknown-target errors.
- **Live HUD and snapshot parity (`mp_runtime`, `mp_cli`, `mp_runner`):** Authored-disabled buttons initialize one live disabled flag that runtime enable/re-disable writes consistently control for diagnostics, styling and consumed pointer input. Snapshots retain the replay HUD for rendering and text assertions, including compiled `--hide-ui` assertions, while preserving PNG evidence and blank/state/depth error priority. `mp snap --crop` accepts explicit `--out` paths with exact cropped PNG dimensions.
- **Wave 8 `--no-audio` templates/sim/snap, `--canvas` layout, `mp snap`/`doctor` parity & tests (`mp_cli`, `mp_tools`, `mp_runtime`):** Disabled `mindpalace-runner` default features in generated `host/Cargo.toml` across `rust`, `luau`, `3d`, and `slice` templates behind `default = ["desktop-audio"]` (`desktop-audio = ["mp_runner/desktop-cpal"]`); added `--no-audio` to `mp sim` and `mp snap` and forwarded it from `mp check --no-audio` so all cargo stages pass `--no-default-features`; scaled starter entity positions, camera center, and SDF sizes proportionally when `mp new --canvas <W>x<H>` is specified; allowed `mp snap --input` to combine with `--dom`, `--ascii`, and `--crop`; unified `find_prebuilt_bin` to check the host `[[bin]]` name as well as package name and wired `--no-build`/`--no-audio`/`--profile` through `mp snap --shots`; resolved directory `"scene": "."` entries via `mindpalace.toml`'s `main_scene` with canvas-size defaults when dimensions are omitted; probed `$CARGO_HOME/bin` and `$HOME/.cargo/bin` in `mp doctor` when `rustc`/`cargo` are missing from `PATH`; and added unit tests covering all fixes plus UI-only `ui.theme.font` auto-loading, `GamePlugin::on_scene_loaded` tilemap persistence, `cargo_stage` progress-line filtering, and `wasi-sdk > 34` fail-closed guards.
- **Wave 8 runtime modals, `ui.theme.font`, `on_scene_loaded`, storage drain safety, `CameraBounds`, clippy JSON filter, and `wasi-sdk > 34` guard (`mp_runtime`, `mp_cli`):** Rendered toggled-open UI modals (`false -> true` and `true -> false -> true`) identically to initially-open modals by handling uninitialized modal ranges in `ui::render::walk` and marking layout dirty on modal toggle; auto-loaded `scene.ui.theme.font` in `load_asset_metadata` and suppressed false `NO_UI_FONT` warnings when it resolves; added `GamePlugin::on_scene_loaded` invoked immediately after `load_entities()`; documented host-only `apply_storage_reply` vs game-side `take_storage_reply` semantics; re-exported `mp_ecs::Entity` in `mp_runtime::prelude` and added `CameraBounds::from_world_size` / `from_center_range`; filtered Cargo progress lines out of `cargo_stage` error diagnostics in `mp check --json` so real `error:` / `pkg-config` failures surface; and failed closed before invoking Cargo when `wasi-sdk` major version is `> 34` with an actionable message naming tested `wasi-sdk 34.0`.
- **CLI preflight, diagnostics, web controls, `check`, `bake`, `snap` & `ClipBank::add_wav` (`mp_cli`, `mp_web`, `mp_tools`, `mp_runner`, `mp_audio`):** Probed Android rustup targets in `mp doctor` and failed fast before Gradle in `mp build android` with the exact `rustup target add ...` command; added Unix `SIGKILL`/OOM signal and `rustc --version` reporting for failed `cargo` / `wasm-bindgen` subprocesses plus a `15 MiB` dev `.wasm` warning; appended `set XDG_CONFIG_HOME to a writable directory` hint on `mp doctor --record-engine-path` failure; auto-resolved `<dir>/dist/web` and allowed `--out` with `mp build web --validate-only`; added `max_ticks_per_frame` / `catch_up` to `mp_web.json`, `[web]` in `mindpalace.toml`, and `--max-ticks-per-frame` with a one-time slow-sim clamp warning; formatted embedded `slice` scaffold template and added `scaffold_fmt` test; folded `verify-levels` (`--skip-levels`) and skipped-stage names into `mp check`; added `--strict` and prominent missing-glyph output to `mp bake font`, allowed arbitrary readable paths for `--chars-file`, and added a subdirectory same-stem test for `mp bake atlas`; added a blank tick-0 hint to `mp snap`; and added `ClipBank::add_wav`.
- **Wave 6 preview reload, `WidgetSlot.name`, `register` `AssetSource`, and `snap_matrix` fixes (`mp_runtime`, `mp_tools`, `mp_cli`, `mp_web`):** Verified `preview_server` resolves and reads fresh files across atomic directory swaps with `Cache-Control: no-store`; populated `WidgetSlot.name` across all named widget variants in `ui::build` (not only `Panel`); added regression coverage confirming `AssetSource` is attached before `GamePlugin::register`; and tightened `snap_matrix` hidden-panel test assertions with sibling-overlap regression coverage.
- **Wave 5 seam closure & host/ZIP/MSRV/release-script hardening (`mp_physics_2d`, `mp_render_3d`, `mp_script`, `mp_player_host`, `mp_cli`, `scripts`):** Split `joint_extra.rs` solver helpers into `joint_extra_solve.rs` (both `< 300` lines); unwound partial GPU handles on error paths in `MultiDrawState::new` and `create_material`; aligned `mp_script` storage key limit (`MAX_SCRIPT_KEY_LEN = MAX_KEY_LEN - 7`) with `mp_platform::storage::validate_key`; deleted/filtered `mp.launch.probe` after first resume in `mp_player_host`, propagated `rebuild_for_format` errors in `screenshot.rs`, downgraded per-haptic/per-storage logs to `Log.v` in `EngineShim.java`, and replaced literal queue capacities in `host_seam.rs` with exported constants; verified local-vs-central ZIP header entry names in `zip_scan.rs`; derived `MIN_RUSTC_VERSION` from `SCAFFOLD_RUST_VERSION` (splitting `toolchain_preflight_tests.rs`); and guarded empty array expansions and crates.io poll timeouts in `scripts/publish-crates.sh`.
- **CLI safety, dry-run, checkpoints, scaffolding & diagnostics (`mp_cli`, `docs/CLI_REFERENCE.md`):** Validated assets on `mp verify --spec --dry-run` and reported `"skipped": true, "reason": "dry-run skips GPU rendering"` instead of counting unrendered snaps; rejected `features.scripting = true` on compiled templates without a `scripting` Cargo feature; reported real `app.ui_mutations().dropped()` in `mp script profile`; made `mp checkpoint save` stage/swap atomically via sibling `.tmp` dirs and verified SHA-256 of every stored file before `checkpoint restore` modifies the project; rejected Google's sample AdMob app ID; treated empty `MINDPALACE_HOME=""` as unset and quoted invalid values; matched Kotlin errors with `line.starts_with("e: ")`; JSON-escaped starter scene names in `--template 3d` and `--template slice`; rejected `--genre` with compiled templates; distinguished missing `storeFile` and incomplete `keystore.properties` in release signing checks; classified malformed `--input` replay files uniformly as validation errors (exit `1`); aligned exit code `3` docs; validated base64 and `\0asm\x01\0\0\0` magic header in single-file HTML bundles; included ~60-byte URL snippets in `--playable` errors; and added `--profile <name>` forwarding on `mp sim`/`mp snap`.
- **Web 3D scaffold, 3D filmstrip stage, and schema/CLI conformance (`mp_cli`, `mp_runner`):** Removed the redundant `wasm32` `render_stage` `None` stub in `--template 3d` so `render_stage_async` is the sole web render-stage path; added compiled-host `snap --filmstrip` routing through the shared 2D+3D `RenderStage` composition path (`mp_runner::filmstrip`) with regression test; added `crates/mp_cli/tests/schema_cli_conformance.rs` and added missing `SpriteOptions`/`Mesh3D`/`Camera3D`/`Custom` fields and `mp_schema` error codes to `mp map`, `validate_hints`, and `mp explain`.
- **C1–C3 hardening (`.gitattributes`, `mp_core`, `mp_schema`, `mp_script`, `mp_runtime`, `mp_web`, `mp_tools`, `mp_cli`):** Added root `.gitattributes` pinning LF text / binary rules; replaced `mp_script` `VisibilityMemory` alpha-0 eviction with real `Visible` component calls (`GameApp::set_visible`/`is_visible`); validated Luau `hot_reload` in an isolated sandbox VM before loading into the live state; defined `MAX_EXACT_SCRIPT_ID` across `mp_core`/`mp_schema`/`mp_runtime` and rejected `id > MAX_EXACT_SCRIPT_ID` with `ID_TOO_LARGE`; re-exported `StorageReply` in `mp_runtime::prelude` and added `GameApp::spawn_named`; exposed read-only `&GameApp` input on `Hybrid3DView`; deduplicated matching `.atlas.*`/`.msdf.*` suffixes in `mp bake --out`; added dead-PID/stale recovery for `SceneWriteLock`; excluded Gradle outputs and followed internal file symlinks with clamped `headroom_bytes` in `mp budget`; added `Visible` to `mp map` / `validate_hints`, `prefabs`/`instances` to `SCENE_FIELDS`, derived UI hint limits from `mp_schema`, added `ID_TOO_LARGE` and CLI error codes to `mp explain`, and added `## Error codes` to `docs/CLI_REFERENCE.md`.
- **Wave 1 fail-closed hardening (`mp_cli`, `mp_runner`, `mp_script`, `mp_audio`, `mp_player_host`):** Restored `verify --spec` scenes atomically via `SceneRestoreGuard` (`Drop`) (`CR-C-01`/`CR-C-06`); latched sticky Luau runtime errors with tick context, exposed per-tick error state for `mp script profile`, failed loudly on unserializable `state` tables, and made `mp_runner` `sim` fail closed on `app.script_error()` (`CR-C-02`); refused malformed `mp_host.json` on Android (`PlayerHost::settings_error`) and validated `mp_host.json` strictly in `mp validate` and `mp build android` (`CR-C-03`); emitted in-loop per-tick `step_p50_ms`/`step_p95_ms`/`step_p99_ms` from `sim --timings` and made `mp check` budgets fail closed (`CR-C-04`); contained `mp_playtest` inside the MCP workspace root and marked it `readOnlyHint: false` (`CR-C-11`); and honored offline `PlayAt`/`PlayNoteAt` `at_frame` scheduling in `mp_audio` (`CR-C-20`/`CR-C-21`).

## [0.21.0] - 2026-12-30

### Added
- **UI & text rendering (`mp_schema`, `mp_runtime`, `mp_render_2d`):** Added `TextDef.wrap` multi-line word-wrapped UI label rendering clamped to widget bounds, `measure_paragraph_height`, `DrawableTexture2D`, 2.5D drop-shadow helper, sprite hit-flash blend, textured particles, and `ShapeKind::Ellipse`/`Hexagon` SDFs.
- **2D/3D gameplay & runtime ergonomics (`mp_runtime`, `mp_physics_2d`, `mp_mobile_kit`):** Added zero-alloc `ActionMap`, `copy_touches_into`, `hit_test_entities_into`, visibility groups, `TweenPool`, `CanvasSpace`, `Physics2dBridge`, `move_and_slide` / `move_and_slide_3d`, opt-in swept CCD, deterministic body sleeping, sensor triggers, `MovingPlatform`, `PlatformerFeel`, `PathFollower`, `CooldownTimer`, `GamePhase` state machine, opt-in serialized resources, isometric projection/picking, `blob47` auto-tiling, seeded noise, `mp_feel` accessibility kit, `VirtualJoystick`, and localization `StringTable` with Arabic plurals.
- **Audio & input (`mp_audio`, `mp_web`, `mp_script`):** Added WAV music streaming, `MusicStream` seek, zero-alloc spatial audio attenuation/pan, cross-platform `GamepadState` with web polling, and Luau `keys_pressed`.
- **Web packaging & portal limits (`mp_cli`, `mp_web`):** Added lossless `--compress-assets` DEFLATE `.rgba.gz` transport, `--no-shell`, WASM memory ceiling reporting, unbundled scene warnings, portal file-count (`1,500`) and bundle-size preflight limits, and `--portal youtube` (15 MiB ceiling, `window.ytgame` offline-safe fallback).
- **CLI & developer tooling (`mp_cli`, `mp_tools`, `mp_runner`):** Added `mp script run`, `sim --until` / `--dump-targets`, `snap --expect-text` / `--run-init` / `--debug-overlay` layers, `playtest --non-spatial`, `rewind` tick diff, `check --no-audio`, `android --low-memory` / `--gradle-heap`, `atlas --scale` / `--preview-png`, `mp new` canvas/orientation flags, named replay targets, `snap_app` helper, version-skew check, `[validation] required_entities`, `.mpbudgetignore`, and `NO_UI_FONT` warning.
- **Documentation:** Added `docs/SAFETY.md` workspace `unsafe` inventory and updated `docs/GAME_DEV_GUIDE.md` and `docs/CLI_REFERENCE.md`.

### Changed
- **Weighted `mp help search` (`mp_cli`):** Ranked exact command-name matches ahead of command-name prefix/substring, keyword, and description/args matches with alphabetical tie-breaking.
- **ALSA-free headless builds (`mp_desktop`, `mp_runner`, `mp_cli`):** Gated `desktop-cpal` so `--no-default-features` CLI and runner builds carry zero `alsa` dependencies.
- **Modular CLI split (`mp_cli`):** Moved `snap_overlay.rs` collider and UI drawing helpers into `snap_overlay_extra.rs` to keep both files under 300 formatted lines.

### Fixed
- **Linux release glibc portability (`release.yml`, `docs/GETTING_STARTED.md`):** Built Linux `x86_64` `mp` release binaries on `ubuntu-22.04` with a post-build `GLIBC_2.35` ceiling check.
- **Android ELF64, Gradle log & NDK LLVM checks (`mp_cli`, `templates/android`):** Validated `e_shentsize >= 64` when `e_shnum > 0` in ELF64 headers, failed closed on unreadable Gradle logs and malformed native split entries in `build.rs`, and probed `aarch64-linux-android27-clang++` and `llvm-ar` in `mp doctor`.
- **Rendering & web compatibility:** Preserved default sprite return statement for shader override contract, removed redundant `&` on `window` in `Reflect::get` for `wasm32` Clippy, and mapped `.rgba.gz` assets to logical keys in browser fetch.
- **Rust 1.100.1 & formatting parity:** Satisfied `clippy::manual_slice_fill`, `manual_flatten`, and `as_chunks_mut` lints, and formatted Wave 16–19 modules with `rustfmt`.
- **Filesystem durability:** Added parent-directory `fsync` in undo operations.

### Tooling/Verification
- Kept `mp capabilities --json` (24,320 / 24,576 B), `mp schema digest` (2,047 / 2,048 B), `mp schema digest --3d` (569 / 1,024 B), and `mp mcp --tools` (7,679 / 8,192 B) locked within ceilings.

## [0.20.0] - 2026-12-28

### Added
- **First-class Web 3D host & input (`mp_web`, `mp_runtime`):** Added `GamePlugin::render_stage()`, multi-object `DrawList3D` in `Hybrid3DFrame`, `mp_web::start_3d`, gameplay keyboard API (`GameApp::is_key_down`/`keys_pressed` + `mp_web` `keydown`/`keyup`/`blur`), `[profile.web]` scaffold, CSP/`file://` diagnostic overlay, and `mp build web --validate-only <dir>`.
- **Core ECS, physics & validation ergonomics:** Added `StableId` serde, `DeterministicRng::from_seed`, `Debug` derives on physics/collision/grid types, non-serde `register_runtime_component`, singleton resources, single-component `GameApp` helpers, `Visible` component, softened `EMPTY_TEXT`/`ZERO_SCALE` warnings, unified `RigidBody2D::dynamic_body`/`static_body` and `Spring2d` preset constructors (`SpringConfig::validate`), and `GameApp::missed_name_lookups()`.
- **Gameplay & 3D rigs:** Added `Banner`/`set_overlay_text`, zero-alloc `TilemapGrid` + `GameApp::tilemap_astar`, `Camera3DRig`, and `Camera3D::project_to_canvas`/`unproject_ray`.
- **Deterministic procedural SFX & host-agnostic audio queue (`mp_audio`):** Added `AdsrEnvelope`, `tone_sweep`, and `noise_burst` 48 kHz stereo builders plus bounded zero-alloc `AudioCueQueue`.
- **Standalone templates & `mp doctor` checks (`mp_cli`):** Emitted `rust-version = "1.96.0"` MSRV in scaffolded `Cargo.toml` manifests and standalone `crates.io` dependency mode in `mp new`, added `rustc >= 1.96.0` and Linux `alsa` probes in `mp doctor`, and added exact `cargo install wasm-bindgen-cli --version <ver> --locked` mismatch hints in `mp build web`.

### Changed
- Bumped the Cargo workspace and all 20 publishable `mindpalace-*` crates (plus workspace examples) from `0.19.0` to `0.20.0`.
- Reclaimed `mp capabilities --json` headroom by tightening redundant descriptions in `command_catalog.rs`.

## [0.19.0] - 2026-12-28

### Added
- **Binary asset inspection & budget gates (`mp bake`):** Added `--inspect` and budget gates across all four bakers (`mp bake mesh --inspect`, `mp bake font --inspect`, `mp bake atlas --inspect`, `mp bake spine --inspect` with `--max-triangles`, `--max-vertices`, `--max-glyphs`, `--max-sprites`, `--max-bones`, `--max-slots`, and `--max-bytes`), emitting deterministic `<= 8,192 B` JSON with pure-Rust SHA-256 digests and exiting `3` on budget overruns or `2` on missing/corrupt artifacts.
- **Deterministic Luau instruction-budget profiler (`mp script profile`):** Added `mp script profile` reporting per-tick min/avg/p95/max Luau instructions, peak tick, watchdog headroom, state hash, and `--max-instructions` budget gate.
- **Scene capacity & asset-reference auditor (`mp scene stats`):** Added `mp scene stats` auditing entity/component counts, UI `256`/`128` headroom, and `--strict-assets` containment checks.

### Changed
- Bumped the Cargo workspace and all 20 publishable `mindpalace-*` crates (plus workspace examples) from `0.18.0` to `0.19.0`.

## [0.18.0] - 2026-12-28

### Added
- **Deterministic rewind scrubber (`mp rewind`):** Added `mp rewind` tick-window scrubber and causal state diff (`--at`, `--window`, `--step`, `--watch`, `--snap-out`) with deterministic JSON output bounded to `<= 16,384 B`.
- **Web portal packaging & runtime bridge (`mp build web`, `mp_web`):** Added `--portal <none|itch|poki|crazygames>` packaging adapters and the `window.MPPortal` ad and deduplicated lifecycle bridge (`gameplayStart`/`gameplayStop`, `commercialBreak`, `rewardedBreak`) with fail-closed fallback replies.
- **Visual PNG diff (`mp diff`):** Added a pure-Rust visual PNG comparator and diff image generator (`--out`, `--threshold`, `--max-diff-pct`) with bounding-box deltas and exit codes `0`/`2`/`3`.
- **Asset budget auditor (`mp budget`):** Added native project asset-size and preset ceiling auditing (`playable`, `web`, `android`, `custom`) with deterministic category reporting and scratch-directory skipping.
- **Read-only MCP tool expansion (`mp mcp`):** Exposed `mp_rewind`, `mp_explain`, `mp_diff`, and `mp_budget` as read-only MCP tools (`readOnlyHint: true`, `destructiveHint: false`, 12 tools total) within the `8,192 B` schema ceiling.

### Changed
- Bumped the Cargo workspace and all 20 publishable `mindpalace-*` crates (plus workspace examples) from `0.17.0` to `0.18.0`.

## [0.17.0] - 2026-12-28

### Added
- **Playable & single-file web bundles (`mp build web`):** Added `--single-file` deterministic offline HTML bundling (pure-Rust base64 encoder and virtual `fetch` shim) and `--playable [--max-bytes <N>]` enforcing a default `5 MiB` playable-ad ceiling, `0` external `http://`/`https://` URLs, and `0` `wasi_snapshot_preview1` imports, reporting `playable`, `playable_max_bytes`, and `playable_headroom_bytes` in `--json`.
- **LAN preview & doctor timing (`mp preview`, `mp doctor`):** Added opt-in `mp preview --lan` for local HTTP web bundle serving (`127.0.0.1` by default, `0.0.0.0` only with `--lan`) and `mp doctor --timing` for per-probe wall-clock timings and actionable hints.
- **Native cross-OS Android verification (`mp verify-artifacts`, `mp verify-device`):** Added native cross-OS `mp verify-artifacts` (ELF64 16 KB alignment, v1/v2 signatures, ABI checks, size ceilings, feature gating) and `mp verify-device --test-back` (Android Back press, background/relaunch foreground checks, and lifecycle/surface/frame logcat marker assertions).
- **Agentic visual debugging & checkpoints (`mp snap`, `mp checkpoint`):** Added `mp snap --filmstrip`, `--debug-overlay` (`bounds`, `colliders`, `ui`, `all`), and deterministic pure-Rust GIF89a `--gif` capture, plus local SHA-256 `mp checkpoint save|restore|diff|list|delete|prune` with deterministic `created_seq` ordering and strict traversal rejection.
- **MCP safety, explanations & payload ceilings (`mp mcp`, `mp explain`):** Added tool safety annotations (`readOnlyHint`, `destructiveHint`), server-enforced execution modes (`--read-only`, `--mode open|cautious|strict`), `mp mcp configure <claude|cursor|codex|opencode>`, `mp explain <code>` for exit codes `0`–`5` and structured error codes, JSON patch nearest-pointer hints, and per-command JSON payload ceilings.

### Changed
- Bumped the Cargo workspace and all 20 publishable `mindpalace-*` crates (plus workspace examples) from `0.16.0` to `0.17.0`.

### Fixed
- **Engine, renderer, runtime, physics & tooling audit fixes:** Hardened runtime init tick, collider masks, hierarchy depth, camera snap, tilemap axes, JSON budget, web pointer lifecycle/tick cap/canvas sizing/UI routing/error scoping, Android JNI sessions/bounded asset reads/swapchain captures/ELF and Gradle checks, desktop preview materials/hide-UI capture/nested watches/GPU cleanup, core CCD/capsule/BVH/spline/pick3 bounds, 2D physics CoM rotation/zero-alloc contact sort/convex validation/pin joints, and schema/UI/render-2d/Spine validation.
- **Fail-closed font baking (`mp bake font`):** Rejected variable fonts containing `fvar` tables and self-overlapping glyph contours with actionable diagnostics.
- **Windows CI & stale-PID lock recovery:** Canonicalized temp paths in Windows tests, replaced `.cmd`/`.bat` and Unix shell fake-tool shims across `crates/mp_cli/tests/` with native cross-platform `rustc`-compiled executables, braced PowerShell variable references before colons in `scripts/install.ps1`, and implemented Win32 `kernel32` `pid_is_alive` detection in `mp serve` for stale `session.lock` recovery on Windows.
- **Release publishing resilience (`scripts/publish-crates.sh`):** Added HTTP 429 `retry-after` timestamp waiting when publishing crates to crates.io.

## [0.16.0] - 2026-12-27

### Added
- **Crates.io & docs.rs publishing preparation:** Prepared all 20 publishable `mindpalace-*` workspace crates with explicit library names, `docs.rs` metadata, `#![deny(missing_docs)]`, READMEs, topological publish ordering (`scripts/publish-crates.sh`), and CI dry-run/parity gates.
- **`mp build web` Phase A & Phase B:** Added the `mindpalace-web` browser host, WebGPU/WebGL2 fallback renderer, `mp build web` / `mp doctor --web` CLI commands, and opt-in `wasm32-unknown-unknown` Luau scripting support (`mlua 0.12.3` with `wasi-sdk-34.0` Wasm EH).

### Fixed
- **Core, 2D, and 3D GPU renderer & mesh baker hardening:** Hardened render graph edges, handles, readback and surface clamps, dynamic rings, MSAA load paths, MPM2/KTX2 handling, and glTF limits/indices/skin truncation/joint order validation.
- **Audio, platform, ECS, mobile-kit, runner, and example hardening:** Hardened resampling, WAV/OGG/stream safety, storage error handling, path normalization, stale entity errors, ad pacing bounds, draft bag portability, tutorial caps, CLI snap/playtest/fuzz parity, and Android/demo lifecycles.
- **Allocator & test isolation:** Hardened TLS allocator unwind guards and removed silent-pass Unix symlink skips.
- **Release workflow & installers:** Added explicit `GH_REPO` context across all `gh release` jobs, bundled `LICENSE-APACHE` and `LICENSE-MIT` in Unix and Windows archives, pinned both installer scripts to `/releases/download/<tag>/`, and enforced strict crates.io parity before un-drafting releases.

### Changed
- Bumped the Cargo workspace and all 20 publishable `mindpalace-*` crates (plus workspace examples) from `0.1.0` to `0.16.0`.

### Added (Track 2 M1 — `mp build web` Phase B: Luau Scripting on WASM, target `v0.16.0`)

- **Luau on `wasm32-unknown-unknown` (`mp_script`, `mlua 0.12.3`):** Upgraded `mlua` from `0.11.6` to `0.12.3` (`luau0-src 0.24.1+luau748`, `mlua-sys 0.14.0`, `maybe-dangling 0.1.2`) and added `crates/mp_script/src/wasm_shim.rs` using pinned SHA-256-verified `wasi-sdk-34.0` C++17 Wasm exception handling (`-fexceptions -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false`), unified Rust-allocator `malloc`/`calloc`/`realloc`/`free`/`aligned_alloc`/`memalign`/`posix_memalign` overrides with a 16-byte header, `init_cpp_runtime()` (`std::sync::Once` over `__wasm_call_ctors`), and zero-import `__wasi_*` stubs (`4e8272f`).
- **Opt-in scripting in `mp_web` and runtime error surfacing (`mp_web`, `mp_runtime`):** Added the `scripting = ["dep:mp_script"]` Cargo feature on `mp_web` (leaving scriptless Phase A builds with `0` Luau crates), optional `script_entry` on `mp_web.json` (`skip_serializing_if = "Option::is_none"`), project-relative `dist/web/scripts/**/*.luau` loading, and defaulted `RuntimeHook::last_error()` / `GameApp::script_error()` (`603b283`).
- **Scripted web CLI and CI (`mp_cli`, `.github/workflows/ci.yml`):** Added `crates/mp_cli/src/web_build/toolchain.rs` (`probe_wasi_sdk()`), Stage 1 `mp_script::check_script_source` preflight, scripted `scripts/**/*.luau` collection, `web_scripting` diagnostics in `mp doctor --web` (exit `4` when `wasi-sdk` is missing for scripted projects), and `--template luau` web scaffolding (`ce475f9`). Extended CI `web-wasm` with pinned `wasi-sdk-34.0`, `mp_script` and `mp_web --features scripting` `wasm32` Clippy, scripted `--template luau` release builds (`<= 10 MiB` raw / `<= 4 MiB` gzip ceilings, `0` WASI imports), and Chromium WebGPU/WebGL2 + uncaught-error overlay checks.

### Verification (Track 2 M1 — `mp build web` Phase B)

- **P0 V8 Wasm-EH probe (`wasi-sdk-34.0`, `mlua 0.12.3`, `wasm-bindgen 0.2.130`, Node `v22.21.1`):** Passed on both Rust `1.96.0` (`2,036,863 B`) and `1.100.1` (`2,045,104 B`) with `0` `wasi_snapshot_preview1` imports, `pcall(error)` recovery, uncaught `error()` propagation, instruction-limit watchdog trip, `16 MiB` OOM catch, and locked 600-tick hash `a323325b725f8342`.
- **Release web bundles (locked, `wasm-bindgen 0.2.130`, Rust `1.96.0`):**
  - Phase A `examples/m2_arcade`: `scripting: false`, raw `.wasm` **2,955,009 B**, gzip `-9` **1,101,913 B**, total **4,340,158 B** (`15` files, `10` assets), `0` Luau crates in `cargo tree`.
  - Phase A `examples/m4_hybrid_3d`: `scripting: false`, raw `.wasm` **2,459,163 B**, gzip `-9` **904,038 B**, total **3,373,411 B** (`9` files, `4` assets), `0` Luau crates in `cargo tree`.
  - Phase B `--template luau` (`phaseb_luau_smoke`): `scripting: true`, `script_entry: "scripts/main.luau"`, raw `.wasm` **4,104,580 B** (`<= 10 MiB`), gzip `-9` **1,478,582 B** (`<= 4 MiB`), total **4,243,458 B** (`8` files, `scripts/helper.luau` + `scripts/main.luau`), `0` `wasi_snapshot_preview1` imports.

### Added (Track 2 M1 — `mp build web` Phase A, target `v0.16.0`)

- **Browser host and renderer (`mp_web`, `mp_render`, `mp_render_2d`, `mp_render_3d`):** Added the `mp_web` browser host crate with strict `mp_web.json` manifest validation, bounded same-origin streaming fetches, async WebGPU initialization with explicit WebGL2 fallback and backend selection (`auto`/`webgpu`/`webgl2`), DPR-clamped canvas sizing, pointer input mapping, gesture-unlocked Web Audio PCM pumping, namespaced `localStorage`, and hybrid 3D + 2D HUD composition (`57b5e58`, `7149fee`, `48fd135`).
- **Web CLI (`mp build web`, `mp doctor --web`):** Added `mp build web [PATH] [--out DIR] [--release] [--json] [--verbose]` and `mp doctor --web [PATH] [--json] [--verbose]` with locked `wasm32-unknown-unknown` builds, exact `Cargo.lock`-pinned `wasm-bindgen-cli` checks, sorted contained asset inventories, atomic `dist/web` publishing, bounded JSON failure excerpts, exits `0`/`1`/`2`/`4`, and fail-closed rejection of scripting, `.lua`/`.luau` trees, and Play SDK features (`df625bd`).
- **CI and docs:** Added the `web-wasm` job to `.github/workflows/ci.yml` across Rust `1.96.0` and `1.100.1` (`wasm32` Clippy `-D warnings`, release `m2_arcade` and `m4_hybrid_3d` bundles, `<= 8 MiB` raw / `<= 3 MiB` gzip `.wasm` ceilings, loopback MIME checks, and pinned `playwright-core@1.52.0` headless Chromium smoke for WebGPU and forced-WebGL2 with isolated network and non-blank frame decoding). Documented the workflow in `docs/CLI_REFERENCE.md`, `docs/GETTING_STARTED.md`, and `docs/README.public.md` without altering `llms.txt` or embedded Skill Pack v32.

### Verification (Track 2 M1 — `mp build web` Phase A)

- **Release web bundles (locked, `wasm-bindgen 0.2.130`, container Rust `1.100.1`):**
  - `examples/m2_arcade`: raw `.wasm` **2,933,744 B**, gzip `-9` `.wasm` **1,101,245 B**, total bundle **4,318,501 B** (`15` files, `10` assets).
  - `examples/m4_hybrid_3d`: raw `.wasm` **2,435,844 B**, gzip `-9` `.wasm` **903,316 B**, total bundle **3,349,700 B** (`9` files, `4` assets).
  - Both passed manifest, `\0asm` magic, zero external HTML URLs, and 4/4 loopback HTTP MIME checks (`text/html`, `application/json`, `javascript`, `application/wasm`). Fail-closed rejection verified for `scripting`, `ads`, `billing`, `play_games`, and `.luau` files (exit `1`, `error_class: "project"`).
- **Wasm & CLI gates:** `wasm32-unknown-unknown` Clippy (`-D warnings`) and builds passed on Rust `1.96.0` and `1.100.1` (fixed `arc_with_non_send_sync` in `mp_web/src/render_texture.rs` by switching `Arc` to `Rc`). Contract suites passed: `web_build` **14/14**, `capabilities_and_help` **2/2**, `docs_contract` **15/15**, `m115_pack_contract` **2/2**, `context_budget` **8/8**.
- **CI-only browser pixel smoke:** Live Chromium WebGPU and forced-WebGL2 pixel qualification executes in `stage` CI (no browser installed locally).

### Changed (Track 1 Closeout Run 3)

- **User-facing contract and docs:** Aligned the public README, getting-started guide, `llms.txt`, and public agent bootstrap with current behavior: structured exits `0`–`5`, the 32,768 B default JSON payload limit, the offline core workflow, fail-closed SDK and consent requirements, current engine limits, unpublished `v0.15.0` status, and base APK `< 5,000,000 B` / 16 KB alignment gates.
- **Community docs and templates:** Added contributor-facing conduct, security, contribution, issue/PR template, and onboarding guidance covering private vulnerability reporting, the Luau sandbox and host-only asset-parser scope, accountable human review, AI/agent disclosure, verification disclosure, and privacy rules.
- **Host build setup:** Documented the opt-in `fast` Cargo profile (`cargo build --profile fast -p mp_cli --bin mp --locked` writes `target/fast/mp`, not auto-installed) and Linux `cpal`/`alsa-sys` prerequisites (`libasound2-dev` and `pkg-config` on Debian/Ubuntu; `alsa-lib-devel` and `pkgconf-pkg-config` on Fedora/Nobara). The size-optimized `release` profile and `Cargo.lock` are unchanged.

### Verification (Track 1 Closeout Run 3)

- **Determinism:** **20/20** comparisons matched all five locked hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`, `7b0025d3cffb17d5`, `a323325b725f8342`) across the 2×2 Rust `1.96.0` and `1.100.1` × debug/release matrix; **4/4** direct optimized `m2_arcade` checks passed across both toolchains.
- **Workspace tests:** Rust `1.96.0` passed **1,519** debug and **1,518** release workspace tests; Rust `1.100.1` passed **1,519** debug workspace tests only (no full release workspace run or claim for that compiler). The Rust `1.96.0` workspace runs covered **188** harnesses (**165** nonempty); each measured workspace run passed **7/7** Java scenarios with **0** failed or ignored tests. Workspace Clippy (`--all-targets`, `-D warnings`) passed on both toolchains and `fmt` passed on Rust `1.96.0`.
- **Zero allocation:** On each toolchain, **13/13** release zero-allocation suites and **20/20** tests passed with zero heap allocation.

### Fixed (Track 1 Wave 1B — Engine Hardening)

- **C1 — Script checker, recovery and visibility (`mp_script`):** Stage 1 checking now scans comments, long brackets, escaped quotes, backtick literals and code inside unescaped `{ ... }` interpolations (nested braces, strings, comments and backticks), and finds full-source multiline `require`s with accurate line numbers. Reload retries failed initial loads and `on_init`, keeps `$last_good` snapshots on runtime errors, and bounds migration cloning while rejecting cycles and deep shared aliases. Per-VM `VisibilityMemory` preserves authored alpha/RGB with bounded slots; scoped bridge calls reject malformed arguments and coercions without mutating state.
- **C2 — Frame preservation and UI diagnostics (`mp_runtime`):** Pushing a scene freezes the full base frame—entities, authored effects and styled HUD quads—and popping restores it along with stacked texture slots and retirement. UI diagnostics report dropped names and pins plus scrolled display rects; modals in scrolled containers ignore the inherited scroll offset, and badge/pin layout keeps handles and authored IDs stable.
- **C3 — 2D renderer pass state and reuse (`mp_render_2d`):** Per-pass dynamic viewport rings and instance buffers reset per frame. `Material2dCache` keys pipelines by format, rebuilds bind groups on format changes and resets per-frame uniforms; polygon overflow replaces buffers without retaining them. `RevealMaskPass` rebuilds for format changes, and headless and layered passes reset per-frame rings before recording.
- **C4 — 3D and desktop texture/format rebuilds (`mp_render_3d`, `mp_desktop`):** `Renderer3D::set_texture` and `rebuild_for_format` retain custom texture bindings across format rebuilds and clear stale texture bind groups when untextured. Desktop `reconcile_format`/`rebuild_graphics_state` rebuild `Renderer2D` and `Material2dCache` with failure rollback; `PreviewTextures` reuses same-device slot generations and publishes drawable revisions only after complete binding and retention; preview revisions preserve custom shaders and startup failures return errors without recording.
- **C5 — Player host renderer recovery and screenshot parity (`mp_player_host`):** `ensure_renderer` retries renderer creation and format rebuilds with bounded `FailureLog` logging and no permanent failure latch, resetting after successful rebuild, resume, revision changes and device loss. `draw_ui_passes` clears `ui_base`, `ui_scroll` and `ui_overlay` before the no-UI early return; screenshot passes match live UI pass ordering.
- **C6 — Prefab instance, tilemap and patch validation (`mp_schema`, `mp_tools`):** Prefab expansion validates each expanded instance entity and effect target, and asset validation covers expanded instances. Tilemaps reject reserved implicit-empty legend keys (`" "` and `"."`) with `RESERVED_TILE_KEY`. `apply_patch` applies RFC 6902 operations to a clone and commits the document only when every operation succeeds.
- **C7 — Audio mixer and physics clipping hardening (`mp_audio`, `mp_physics_2d`):** `bounded_sample` sanitizes non-finite samples, gains and pitch, and the mixer saturates 32 full-scale voices without poisoning other voices. 2D physics clipping emits ordered, direction-preserving unique Sutherland–Hodgman endpoints, keeps polygon contacts finite and unique, and uses fixed-capacity `BodyIndex` with overflow accounting (`dropped_contacts`) and canonical hashing.
- **Host-contract correction (`c0e8f23`):** Added `mp_cli` host-contract coverage for bounded renderer retry and recovery (`ensure_renderer_retries_with_bounded_logging_and_recovers`), clearing all UI batches when a scene has no UI (`ui_batches_clear_when_scene_has_no_ui`), preserving custom shaders across preview rebuilds (`preview_revision_rebuild_preserves_custom_shader`), and returning a startup failure without recording (`preview_startup_failure_returns_error_and_skips_recording`).
- **Fixture corrections:** Updated test fixtures for expanded schema validation (`4a83d61b`) and deferred malformed typed prefab fixtures in `mp_runtime` and `mp_script` to runtime rejection after scene validation (`c77ae6e3`).

### Verification (Track 1 Wave 1B)

- **Determinism:** **20/20** locked hash checks passed across **4/4** compiler/profile cells; **4/4** direct optimized `m2_arcade` simulations at seed 42, tick 600 matched replay `ed1947465865795a` and no-input `f55156021c8928ca`. Other baselines unchanged: scaffold `04f1d8d81584f121`, physics `7b0025d3cffb17d5`, Luau `a323325b725f8342`.
- **Rust `1.96.0`:** `fmt` and workspace Clippy (`--all-targets`, `-D warnings`) passed; workspace tests passed in debug (**1,519**) and release (**1,518**). Release zero-allocation passed **13/13** suites and **20/20** tests; `mp_script` reported `rust_allocs=0` and Lua memory delta **0 B**.
- **Rust `1.100.1`:** Workspace Clippy (`--all-targets`, `-D warnings`) passed; workspace tests passed in debug (**1,519**). Release zero-allocation passed **13/13** suites and **20/20** tests with the same `mp_script` metrics (`rust_allocs=0`, **0 B** Lua delta).
- **Android NDK Clippy:** **9/9** crates passed (`arm64-v8a`, API 27).

### Fixed (Track 1 Wave 1A — CLI and Compiled Runner)

- **Determinism:** `verify-determinism-matrix.sh` cleans up only its own working files and requires an explicit pass for each exact physics and Luau test name. A filter matching no tests no longer counts as success.
- **CLI automation:** Compiled runs receive absolute paths and `mp sim` honors `--time`. Delegated JSON must contain one object; documented exits `0`–`5` pass through, including revision conflicts (`5`). `mp batch` and `mp verify --spec` enforce the simulation tick limit and reject blank captures.
- **Android packages:** `mp build android` checks native libraries in the APKs and AAB rather than stale intermediates, requires game libraries for the selected ABIs and applies the base release size gate to the largest eligible arm64 APK. Diagnostics distinguish obsolete JNI layouts, missing outputs and alignment tool failures.
- **Checks and diffs:** `mp check` reports skipped Cargo checks on data-only projects, and `mp verify-levels` reports when no compiled solver is available. Luau analyzer diagnostics map back to original lines and columns. Snapshot diffs count each added or removed entity once in stable-ID order.
- **Project tools:** `mp capabilities --json` lists the diagnostic tick limit and asset and undo errors. `mp map` includes materials, screen-space components and tilemaps. `mp new` validates the game ID and template before writing; mesh and Spine bake outputs resolve relative to the project root.
- **Compiled snapshots:** Full frames, `--crop` and `--shots` share the registered plugin’s render path. A depth failure exits `4` before writing the affected PNG. Shots reuse a render stage only while scene and size match. `mp snap --shots <spec> --json` respects the default 32 KB cap; use `--verbose` for the full report. Conflicting snap modes are rejected; `--query` remains repeatable.
- **Spatial queries:** `mp snap --query` addresses unnamed drawables by live stable ID (`#<id.raw()>`). Bounds combine emitted shapes, sprites, nine-slices, glyphs and tilemap cells per entity. World geometry follows the camera; screen-space geometry bypasses it.
- **Fuzzing:** The compiled runner processes replay steps in one pass, preserving order within each tick. Detectors now catch non-finite transforms on unnamed entities and retain panic messages. `mp fuzz` exits `1` on a detected fault. Save a repro with `--repro-out <file>` and replay it with `mp sim --input <file>`.

### Verification (Track 1 Wave 1A)

- **Linux:** `fmt` passed on Rust `1.96.0`; workspace Clippy (`--all-targets`, `-D warnings`) passed on `1.96.0` and `1.100.1`. Workspace tests passed in debug on each compiler (**1,471**) and in release on `1.96.0` (**1,470**), each run covering 185 suites with 0 failed, ignored or filtered tests. Rust `1.100.1` also passed 15 focused gesture checks; release checks on that compiler were targeted only.
- **Java on each compiler:** With `MP_REQUIRE_JAVA=1` and OpenJDK/javac `21.0.13.1`, **49 tests across 3 suites** passed, including 7 `compiled_java_*` scenarios. The separate policy test also passed. No skips.
- **Release zero-allocation on each compiler:** **20/20 tests** passed across 13 binaries. `mp_script` reported `rust_allocs=0` and Luau memory `512,584 B` → `512,584 B` (`0 B` delta).
- **Determinism:** **20/20** checks passed across **4/4** compiler/profile combinations (5 per combination, including 8 exact named test passes across the matrix). **4/4** direct optimized `m2_arcade` simulations at seed 42, tick 600 matched replay `ed1947465865795a` and no-input `f55156021c8928ca`. Other baselines unchanged: scaffold `04f1d8d81584f121`, physics `7b0025d3cffb17d5`, Luau `a323325b725f8342`.

### Added (Track 2 Step 1 — Luau Authoring Verbs)

- **Bridge validation:** Added safe validation for authoring inputs and handles; invalid handles or inputs fail safely, with allocation boundaries kept explicit.
- **Prefab lifecycle:** Added verbs to spawn and despawn prefabs.
- **Visuals and motion:** Added visual controls and tween authoring verbs.
- **Scene UI and HUD:** Added scene UI and HUD authoring verbs.
- **Camera and tiles:** Added camera controls and tile authoring verbs.
- **Session storage:** Added session-scoped storage with keys of 1–57 bytes and UTF-8 values up to 4,096 bytes; writes do not auto-save and storage does not provide snapshots.
- **Audio and synth:** Added audio and synth authoring verbs; queued audio is not playback, and generated script projects do not include an audio bank.
- **Scene transitions:** Added transition verbs for `.json` scene paths up to 1,024 bytes and a stack limited to 8 entries.
- **Typed analyzer-only API:** Added typed Luau authoring declarations for analysis only; they do not add runtime APIs.
- **Skill pack and docs:** Updated the skill pack to v32 (digest `2c5b4205d6194c68`) and documented the authoring surface. CRLF references: 17,658/20,480 B (2,822 B reserve); template: 19,561/22,528 B.

### Verification (Track 2 Step 1 — Luau Authoring Verbs)

- C9 analyzer suite: **12/12**, including real strict checks **6/6** with Luau `0.751`.
- Determinism matrix: **20/20**; optimized `m2_arcade`: **4/4**.
- Rust `1.96.0`: `fmt` and Clippy passed; debug **1,424**, release **1,423**; Java **7/7**. Rust `1.100.1`: Clippy passed, debug **1,424**, Java **7/7**; no full release workspace result claimed.
- Release zero-allocation: **13 suites / 20 tests** on each toolchain; `rust_allocs=0` and Lua memory delta **0 B**.
- Android NDK Clippy: **9 crates**, `arm64-v8a`, API 27.

### Fixed (Parallel Zero-Allocation Tests)

- **Test isolation:** Nine shared allocation counters are now thread-local, so unrelated allocations on parallel `libtest` threads no longer count. Tests still assert zero allocation events or zero requested bytes on the measured thread. Production code and CI are unchanged.
- **Verification:** On each of Rust `1.96.0` and `1.100.1`, all 13 suites (20 tests) passed once in debug with default parallelism and 10 times in release with four threads. Both `mp_render_2d` tests passed 20 additional four-thread release runs per compiler. **520/520** test executions passed in total. All 22 `mp_script` measurements recorded 0 Rust allocations and 0 B of Lua memory growth.
- **Determinism:** The 2×2 compiler/profile matrix passed **20/20** locked hash checks. Direct release runs of `m2_arcade` passed **4/4** hash checks.

### Fixed (R26 — Overlapping Touches)

- **Gestures (`mp_runtime`):** A second touch no longer cancels an active drag. With `multi_touch = false` (still the default), the original pointer keeps sending `DragMove` events. Overlap blocks new gestures until the last pointer lifts, so pinch-like motion before a drag starts produces no gesture. Explicit `multi_touch = true` still tracks pointers independently.
- **Drag completion:** On `Up`, a qualifying `Swipe` precedes `DragEnd { cancelled: false }`. `Cancel` emits one `DragEnd { cancelled: true }` without a swipe or handoff. Warmed zero-allocation tests now cover both release orders, pinch-like motion and cancellation.

### Changed (Documentation)

- **README:** Reorganized around how to verify the engine’s claims, documented current limitations and identified `v0.15.0` as upcoming, not shipped.

### Verification (R26)

- `fmt` passed on Rust `1.96.0`. Workspace Clippy (`--all-targets`, `-D warnings`) passed on Rust `1.96.0` and `1.100.1`.
- Workspace tests: **1,345** passed in debug on each compiler; **1,344** passed in release on `1.96.0` only. Each run covered 174 harnesses (151 nonempty), with 0 failed or ignored tests. Java 21 passed 7/7 distinct scenarios across 9 invocations per run, with no skips.
- Release `zero_allocation` on each compiler: **13/13 suites, 20/20 tests** passed. `mp_script` reported `rust_allocs=0` and Lua memory `504,320 B` → `504,320 B` (`0 B` delta). These measurements apply only to the tested workloads.
- Determinism: **20/20** checks passed across 4/4 compiler/profile combinations (2 compilers × debug/release × 5 locked hashes), plus 4/4 direct release checks for `m2_arcade`.
- Host Android NDK Clippy (API 27, `arm64-v8a`, base crates only): 8/8 passed.

### Fixed (Audit-84be80b Hardening Pass)

- **Audio & Android (`mp_audio`, `mp_android`):** Documented the 48 kHz (`DEFAULT_SAMPLE_RATE`) clip normalization invariant on `Mixer::set_sample_rate` (already called on Android reopen), routed `init_window_surface` failures through a single bounded `reset_device` retry, and emitted `value_too_large` for oversized storage values while keeping `bad_payload` for invalid keys (`68165bb`).
- **Performance & 3D (`mp_physics_2d`, `mp_render_2d`, `mp_render_3d`):** Replaced all-pairs narrowphase in `PhysicsWorld2D::step` with a zero-alloc 1D sort-and-sweep broadphase over `ColliderShape::aabb()`, replaced quadratic `iter_mut().take(end).skip(start)` in `QuadBatch::stable_sort` with `&mut instances[start..end]`, and exposed `Renderer3D::depth_failed()` (`b370379`).
- **Runtime & Core (`mp_runtime`, `mp_core`):** Replaced unchecked subtraction/addition in `MemoryStorage::set` with `saturating_sub`/`saturating_add`, and added order-independent `DeterministicRng::for_entity(seed, tick, entity_id)` while preserving `04f1d8d81584f121` (`2d5fd81`).
- **Docs & CI (`docs`, `mp_cli`, `ci.yml`):** Documented that the `arabic-forms` font preset covers Unicode presentation glyphs only (no RTL bidi/contextual shaping), and added the full `mp_player` Android feature matrix (`monetization-admob`, `monetization-levelplay`, `billing-googleplay`, `play-games`, `scripting`) to `android-ndk-check` in `.github/workflows/ci.yml` (`83b030d`).
- **Scenes & validation:** Retire and reuse texture slots after committed scene changes without disturbing paused scenes. Cancel orphaned scene swaps on reload or reset. `mp validate` now warns when a 2D scene declares extra transitions the runtime ignores (`37e9f3d`).
- **Game & platform hosts:** Restore Star Sweeper’s entity pools without losing active objects. Android now counts dropped storage replies per session but does not guarantee delivery. When IME is unavailable, desktop preview queues cancellations as reply space permits and maintains redraw cadence across early wakes (`c4d6841`).
- **Snapshots & benchmarks:** Compiled `mp snap` (including `--shots`) and the hybrid example’s `--snapshot` now exit `4` before reading back a frame with a failed 3D depth target. Opt-in `mp bench --physics` measures CPU steps without a GPU; the default renderer benchmark is unchanged (`5e8a87f`).

### Verification (Audit-84be80b Hardening Pass)

- Determinism: **20/20** checks passed (Rust `1.96.0` and `1.100.1` × debug/release × 5 locked hashes).
- Rust `1.96.0`: `fmt` and workspace Clippy (`-D warnings`) clean; workspace tests passed in debug (1,341) and fat-LTO release (1,340).
- Rust `+1.100.1`: workspace Clippy (`-D warnings`) clean; 1,341 debug workspace tests passed. No full release workspace run on this compiler.
- Each workspace run: 174 harnesses (151 nonempty), 0 failed or ignored tests, and 7/7 distinct Java 21 scenarios passed.
- Dedicated release `zero_allocation` on each compiler: **13/13 suites, 20/20 tests** passed. `mp_script` reported `rust_allocs=0` and Lua memory `504,320 B` → `504,320 B` (`0 B` delta).
- Host Android Clippy (Rust `1.96.0`, API 27, `arm64-v8a`): 8/8 base crates and 5/5 individually enabled `mp_player` features passed.
- Release `mp bench --physics` (1,000 frames per workload): `avg_step_ms` was `0.030465069`, `0.074218236`, `0.19105579` and `0.27264677` for 50, 100, 200 and 256 bodies respectively. Informational only; no timing gate.

### Added (Priority 5.5.4 — Compiler-Matrix Determinism)

- Locked 600-tick cross-compiler/profile determinism hash tests: `mp_physics_2d::physics_integration::locked_600_tick_world_hash_is_compiler_and_profile_invariant` (`7b0025d3cffb17d5`) and `mp_script::determinism::locked_600_tick_luau_state_hash_is_compiler_and_profile_invariant` (`a323325b725f8342`) (`d0da068`).
- Added `scripts/verify-determinism-matrix.sh` verifying all 5 locked hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`, `7b0025d3cffb17d5`, `a323325b725f8342`) across the 2×2 `1.96.0`/`1.100.1` × `debug`/`release` matrix (`8a12388`).
- Expanded `.github/workflows/ci.yml` `determinism` job to `os: [ubuntu-24.04, windows-latest]` × `toolchain: ["1.96.0", "1.100.1"]` covering both `debug` and `release` profiles, locked by `docs_contract` (`fcccfe2`).

### Verification (Priority 5.5.4)

- `./scripts/verify-determinism-matrix.sh`: PASS across all 4 cells (`1.96.0`/`1.100.1` × `debug`/`release`) and all 5 locked hashes.
- Dual-toolchain `fmt --check`, workspace Clippy (`1.96.0` & `+1.100.1`, `-D warnings`), and Host Android `arm64-v8a` Clippy (8 crates): PASS.
- Protected paths (`Cargo.toml`, `Cargo.lock`, `crates/mp_schema/`, Skill Pack v31 `35c62196fe5d401f`, `llms.txt`, `docs/CLI_REFERENCE.md`, dev `AGENTS.md`): `0 B` diff.

### Fixed (5ef0fef Stabilization Pass)

- **Scripting (`mp_script`, `mp_runtime`):** Cached and cycle-guarded relative `require(...)` (reading `root.join(&resolved)`), fail-safe `ScriptPlugin` initialization (`FailedRuntimeHook`), strict non-coercing string decoding in `bridge_ui`, fixed-tuple decoding in `pos`/`set_pos` to preserve 0 Rust heap allocations per tick, VM-local bounded `LogRing` draining, and canonical `state_hash` serialization (`4b16c4e`).
- **Physics (`mp_physics_2d`):** Canonicalized `-0.0` to `0.0` in `world_hash`, verified canonical `BodyId` pair ordering and `sep >= 0.0` separation filtering, and added regression tests for `-0.0` hashing and flush-touching sliding boxes (`4eea7d2`).
- **CLI & Tools (`mp_cli`, `mp_tools`):** Hardened `mp scene undo` (`written_rev` exit-`5` conflict check, `--force` override, `record.scene` verification, missing vs. corrupt sidecar distinction, propagated removal errors), defaulted bare `mp snap` to the project scene, validated `.scene3d.json` `mesh.src`/`mesh.texture` assets via `resolve_within(root, base_dir, ...)` with populated hints, and hardened `bake_mesh` against multi-mesh/multi-primitive inputs, wrong material indices, and `read_u32` offset overflow (`d0cc541`, `dde4016`).

### Verification (5ef0fef Stabilization Pass)

- Rust 1.96.0: `fmt --check` and workspace Clippy (`-D warnings`) clean; debug workspace tests 174 suites, 1,300 passed, 0 failed/ignored (`MP_REQUIRE_JAVA=1`, `android_adapters` 36/36); release workspace tests 174 suites, 1,299 passed, 0 failed/ignored (`MP_REQUIRE_JAVA=1`).
- Rust `+1.100.1`: workspace Clippy (`-D warnings`) clean; debug workspace tests 174 suites, 1,302 passed, 0 failed/ignored (`MP_REQUIRE_JAVA=1`).
- Release `zero_allocation`: **13/13 suites, 20/20 tests** on BOTH `1.96.0` and `+1.100.1`; `mp_script::zero_allocation` reports `rust_allocs=0`, Lua memory `504,320 B` -> `504,320 B` (`0 B` delta) on both toolchains.
- Host Android `arm64-v8a` Clippy across 8 crates (`mp_android`, `mp_player_host`, `mp_mobile_kit`, `mp_physics_2d`, `mp_render_3d`, `mp_script`, `m2_arcade`, `m4_hybrid_3d`) passed with `-D warnings`.
- Locked hashes unchanged: `ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`. `mp schema digest`: `2,025 B` (`--3d`: `281 B`). Skill Pack v31 (`35c62196fe5d401f`) untouched.

### Added (Priority 5.5.3)

- `llms.txt`: 1,955 B; `mp schema digest`: 2,025 B (2,048 B ceiling, SHA-256 `ba06a37b1a18bb9ee24c7f713184d0505e9a77a76027fbd0b139ab7a214700e5`); `mp schema digest --3d`: 281 B.
- Skill Pack v31 digest `35c62196fe5d401f`: CRLF `SKILL.md` 988 B, `AGENTS.md` 1,020 B; references `android-release` 2,546 B, `audio-and-fx` 2,832 B, `play-services` 3,168 B, `rust-api` 5,625 B, `scene-and-ui` 4,212 B (18,383/20,480 B total, 2,097 B headroom); pack total 20,391/22,528 B (2,137 B headroom).

### Verification (Priority 5.5.3)

- Pre-completed Rust gates: 1.96.0 `fmt`, Clippy, debug, and release; release workspace 173 suites, 1,286 passed, 0 failed/ignored. `+1.100.1` Clippy and debug; 173 suites / 1,286 tests.
- Release zero-allocation: 13/13 suites, 20/20 tests on both toolchains; `mp_script::zero_allocation` reports `rust_allocs=0`, Lua memory 504,320 B → 504,320 B (0 B delta). Targeted gates: `docs_contract` 15/15, `m115_pack_contract` 2/2, `android_adapters` 36/36 (Java 21 compiled scenarios 7/7), `context_budget` 8/8, `token_benchmark` 1/1, `kv_cache_stability` 2/2, and `json_contract` 54/54. Locked hashes unchanged: `ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`.
- Deterministic E2E: Spine multi-bone (7 bones, 3 animations) 103,617 B, digest `cf7397aa4021bf79`; JSON and baked output identical on repeat. Latin-1 Silkscreen font: 191 chars / 189 glyphs / 0 missing, 784×784; font and JSON identical on repeat.
- Android `arm64` Clippy exact requested gate passed with `-D warnings`.

### Added (M18.1 — Opt-In Luau `--!strict` Scripting)

- New opt-in crate `crates/mp_script` (`mlua = "=0.11.6"` MIT, `luau` + `serialize` + `send`, no `luau-jit`; `luau0-src v0.18.3+luau709`, `mlua-sys v0.10.0`): sandboxed Luau VM with `16 MiB` heap ceiling, `1,000,000`-interrupt watchdog, stripped nondeterministic/unsafe globals (`io`, `debug`, `loadfile`, `dofile`, `math.random*`, `os.clock/time/date`), confined relative `require`, flat `u64` `StableId` `mp.*` handle bridge (entities, transforms, visibility, UI, SFX, haptics, RNG, trig, clock), lazy canonical `state_hash`/`mp diff` integration via zero-dependency `mp_runtime::RuntimeHook`, Stage 1 `--!strict`/purity/`require`/syntax checker, and state-preserving mid-play hot reload (`mp_desktop::HotReload` watches `scripts/*.luau`).
- Feature gating & CLI: `[features] scripting = false` (default) and containment-checked `[scripting] entry` in `mindpalace.toml`, `HostSettings.script` in `mp_host.json`, optional `scripting` feature on `mp_player_host`/`mp_player`/`mp_runner`, Android `build.gradle.kts` `mpFeatures` + `scripts/` asset sync, `verify-feature-gating.ps1` (`luau_`/`mlua_`/`lua_newstate` check + `-Expect scripting`), Stage 1 gate in `mp check --json` (optional `luau-analyze` escalation), `mp new --template luau`, `mp doctor`/`mp capabilities` reporting, and UpperCamelCase `scaffold::ident_for`.
- Skill Pack bumped to v30 (`70aa7e5262779d4d`, preserving `(29, "e0d4bf4326a7dd2b")` in `HISTORICAL_PACK_DIGESTS`; `SKILL.md` 998 B, `agents-root.md` 987 B, `references/*` 18,330 B CRLF / 2,150 B headroom under 20,480 B, pack total 20,315 B / cap 22,528 B).

### Verification (M18.1)

- Rust 1.96.0: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,276 passed / 0 failed / 0 ignored (170 suites, `MP_REQUIRE_JAVA=1`); release workspace tests 1,275 passed / 0 failed / 0 ignored (170 suites, `MP_REQUIRE_JAVA=1`).
- Rust 1.100.1: workspace `clippy -D warnings` clean; debug workspace tests 1,276 passed / 0 failed / 0 ignored (170 suites, `MP_REQUIRE_JAVA=1`); all 13/13 release `zero_allocation` suites pass (20/20 tests).
- 13/13 release `zero_allocation` suites pass on both toolchains, including `mp_script::zero_allocation` (600 ticks: **0 Rust heap allocations**, Luau VM memory `504,320 B` → `504,320 B`, **0 B delta**); locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`) unchanged; `mp schema digest` = `2,025 B`, `--3d` = `281 B`.
- Live `--template luau` E2E: `mp check --json` 7/7 stages PASS, repeat `mp sim --json --ticks 60 --seed 42` identical `state_hash` (`cdba48f3acbcbf0e`), `mp snap --dom` & `mp fuzz --ticks 300` PASS.
- Android: `arm64-v8a` Clippy clean across all 8 crates (incl. `mp_script`); base `examples/m2_arcade` `arm64-v8a` release APK **4,683,386 B** (`< 5,000,000 B`, `verify-feature-gating -Expect none` **`native scripting absent`**); opt-in `scripting = true` `arm64-v8a` release APK **5,763,905 B**, `4/4 LOAD` at `0x4000`, `zipalign -c -P 16 4`, `apksigner verify`, `:app:verifyReleaseApk`, `verify-feature-gating -Expect scripting`, `DT_NEEDED` clean (**no `libc++_shared.so`**); `mp_api35_x86_64` emulator smoke check (`6,517,982 B`) PASS (live PID `2234` before/after tap+swipe, `Awake`, `320x640` PNG `7,631 B`, `0` logcat errors).

### Fixed (CI Java Gate, Docs Anti-Drift & Android Adapters)

- **CI Java Gate (`.github/workflows/ci.yml`):** fail-closed JDK 21 configuration via runner-provided `JAVA_HOME_21_X64` (`javac -version` verified; no unpinned or guessed action SHAs) plus `MP_REQUIRE_JAVA: "1"` on the Linux and Windows `quality` test steps so the Java 21 bridge harness cannot silently skip in CI.
- **Docs Anti-Drift:** synced `docs/CLI_REFERENCE.md` raw `mp schema digest` to `2,025 bytes` / SHA-256 `ba06a37b1a18bb9ee24c7f713184d0505e9a77a76027fbd0b139ab7a214700e5` (`--3d`: `281 bytes`), removed stale `Pack v25` reference, documented every top-level `COMMAND_CATALOG` subcommand, fixed the `docs/AI_AGENT_WORKFLOW.md` fragment and `mp snap --scene <file|dir>` description, updated `docs/GETTING_STARTED.md` to `JDK 21`, and added `cli_reference_matches_schema_digest_fixture` + `cli_reference_subcommands_cover_command_catalog` in `docs_contract`.
- **Android Adapters (`AND-23`, `AND-26`, `AND-30`):** updated `AdLifecycle.java` (template + `examples/m2_arcade`) to remove pending loads before checking placement mismatches (emitting `load_error` / `placement_mismatch` with `Log.w` so subsequent loads cannot wedge) and to log JSON encoding failures instead of swallowing them; switched `BillingAdapter.productCache` to `ConcurrentHashMap`. Added compiled Java 21 regression scenario `ad_mismatch_and_billing_concurrency` (7/7 Java harness tests passing).

### Verification (CI Java Gate, Docs Anti-Drift & Android Adapters)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,257 passed / 0 failed / 0 ignored (163 suites); release workspace tests 1,256 passed / 0 failed / 0 ignored (163 suites) on both toolchains (`MP_REQUIRE_JAVA=1`).
- 12/12 release zero-allocation suites pass (19/19 tests, 0 observed Rust heap allocations); 7/7 compiled Java 21 harness tests pass; 15/15 `docs_contract` tests pass; locked simulation hashes unchanged.
- Android: `aarch64-linux-android` Clippy clean across all 7 crates (`-D warnings`); `examples/m2_arcade` `arm64-v8a` release APK **4,683,258 B** (`< 5,000,000 B`), `4/4 LOAD` at `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.

### Added (Priority 5.5.1)

- Shared compile-time command registry (`crates/mp_cli/src/command_catalog.rs`) paired with a `Cli::command()` ↔ `COMMAND_CATALOG` ↔ `agent_pack::PACK` 1:1 parity test and KV-cache-stable `mp capabilities --json` (14,288 B, sorted keys, zero timestamps or machine paths, reporting `schema_digest`, `schema_3d_digest`, `skill_pack`, `features`, `limits`, `exit_codes`, `error_codes`, and `commands`).
- Deterministic ranked command discovery via `mp help search "<phrase>" [--limit N] [--json]` (`help_command.rs`) with `disable_help_subcommand = true` and full clap help fallback (`mp help`, `mp --help`, `mp help sim`, `mp help scene`, `mp help scene patch`).
- Content-derived LF-normalized 16-hex FNV-1a scene revision tokens (`rev` in `mp validate --json`, `scene_rev` in `mp map --json`, `prev_rev`/`rev` in `mp scene set|patch|undo --json`), optimistic concurrency guard `--expect-rev <REV>` returning exit `5` (`EXIT_CONFLICT`, `REV_MISMATCH`, structured `diff` when prior undo snapshot matches), and single-step atomic `mp scene undo [PATH] [--dry-run] [--json]` backed by `.mindpalace/undo/` (`.gitignore`d, untouched by `--dry-run`/no-ops, `NO_UNDO_SNAPSHOT` exit `2` when absent).
- Repo-root `llms.txt` (1,918 B, `< 2,048 B`) and isolated `docs/AGENTS.public.md` (1,462 B, `< 1,500 B`) mapped to mirror-root `AGENTS.md` during public mirror publishing with exact `cmp -s` verification, wiki exclusion, and `docs_contract` leak/link checks.
- Skill Pack bumped to v29 (`e0d4bf4326a7dd2b`), preserving `(28, "7e0f2f099a6639f1")` in `HISTORICAL_PACK_DIGESTS`, documenting M16.1 + Priority 5.5.1 with `"mp capabilities --json first; use nothing not listed"` (`SKILL.md` 998 B, `agents-root.md` 987 B, `references/*` 18,007 B CRLF / 2,473 B headroom under 20,480 B, pack total 19,992 B / cap 22,528 B).

### Verification (Priority 5.5.1)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,254 passed / 0 failed / 0 ignored (163 suites); release workspace tests 1,253 passed / 0 failed / 0 ignored (163 suites) on both toolchains (`MP_REQUIRE_JAVA=1`).
- 12/12 release zero-allocation suites pass (19/19 tests, 0 observed Rust heap allocations on both toolchains); locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`) unchanged.
- `mp schema digest` is 2,025 B (23 B headroom under 2,048 B); `mp schema digest --3d` is 281 B; `mp capabilities --json` is 14,288 B (`< 32 KB`, byte-identical across repeat runs); `llms.txt` is 1,918 B (`< 2,048 B`); `token_benchmark`, `kv_cache_stability`, `context_budget`, `m115_pack_contract`, `docs_contract`, `json_contract`, `capabilities_and_help`, and `scene_rev_undo` all PASS.
- Host Android `aarch64-linux-android` Clippy sanity check passed across all 7 crates (`mp_android`, `mp_player_host`, `mp_mobile_kit`, `mp_physics_2d`, `mp_render_3d`, `m2_arcade`, `m4_hybrid_3d`); Android APK rebuilds and emulator smoke checks skipped as unchanged (0 edits to Android, runtime, render, physics, mobile kit, or example crates).

### Added (M16.1)

- Zero-overhead `RenderStage` seam (`mp_render`, `mp_render_2d`, `mp_runtime`, `mp_player_host`, `mp_runner`) allowing 3D/custom render stages to run inside `PlayerHost` and `mp snap` without adding `mp_render_3d` to 2D games (`0` references in `m2_arcade`).
- `mp_render_3d` ergonomics: 36-byte `Vertex3D` with packed `color: [u8; 4]`, `Mesh3D::upload`, `Camera3D::orthographic`, `DepthOps3D`, `draw_frame_over` compositing, and `ergonomics_pixels` GPU pixel proof.
- Host-only zero-dependency `mp bake mesh` (`mp_tools::bake_mesh`, `mp_cli::bake_mesh_command`) converting GLB/glTF to binary `MPM1` `.mesh` + `.mesh.json` with textured 3D shading (`mesh_io.rs`, `textured.rs`, `textured_mesh_pixels.rs`, `bake_mesh.rs`, `kv_cache_stability.rs`).
- Declarative 3D scene schema `mp_schema::scene3d::Scene3d` (`.scene3d.json`), `mp validate` routing, and `mp schema digest --3d` (281 B, leaving core 2D `mp schema digest` unchanged at 2,025 B).

### Fixed (Review Stabilization)

- Snapshot & component parity: registered `Collider2d` and `Material2d` in `DeclarativePlugin::register`, added `$serialize_error` canonicalization fallback, and aligned `Collider2d::default()` with serde defaults (`layer: 1`, `mask: u32::MAX`).
- UI & gestures: shared `MAX_UI_WIDGETS` (64), `MAX_UI_TEXTS` (32), `MAX_UI_LABEL_BYTES` (96), and `MAX_UI_NAMED_NODES` (64) between `mp_schema::widgets` and `mp_runtime::ui` with repair hints; added opt-in `GestureConfig::multi_touch` (default `false`).
- Grids & signals: replaced fixed-heap A* pushes with an indexed binary min-heap (`heap_pos`) in `mp_runtime::grid`, and drained saturated 0-delay cycles in `PulseRouter::advance_tick`.
- CLI, tools, audio & mobile kit: reported `mp batch` / `mp verify --spec` rollback failures explicitly, enabled `STRIP_16` + 8-bit enforcement in `mp_tools::png_ops::read_png`, smoothed short-note ADSR envelopes in `mp_audio::synth`, and guarded `TutorialSequencer::restore` when empty.
- `mp_physics_2d` overhaul: centroid-relative `ConvexPolygon2D::unit_inertia()`, `ColliderShape::centroid()`, per-triangle fan inertia in `polygon_density_properties` (fixed `m/12` centroid factor), `local_centroid` / `world_center_of_mass()` on `RigidBody2D`, Sutherland-Hodgman 2-plane SAT reference-face clipping (`clip.rs`), signed face-separation axis selection in `sat_min_axis`, accumulated normal/tangent impulses, live rotational positional correction, atomic manifold writes with `dropped_contacts()`, canonical `BodyId` pair order, and slot-reuse-invariant `state_hash()` (`world_hash.rs`).
- Resolved Rust `1.100.1` `clippy::chunks_exact_to_as_chunks` lints in `mp_tools::bake_mesh` and `mp_render_3d` pixel tests.

### Verification (M16.1 & Review Stabilization)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,247 passed / 0 failed / 0 ignored (161 suites); release workspace tests 1,246 passed / 0 failed / 0 ignored (161 suites) on both toolchains (`MP_REQUIRE_JAVA=1`).
- 12/12 release zero-allocation suites pass (19/19 tests, 0 observed Rust heap allocations on both toolchains); locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`) are unchanged.
- `mp schema digest` is 2,025 B (23 B headroom under 2,048 B); `mp schema digest --3d` is 281 B; Skill Pack v28 (`7e0f2f099a6639f1`) is untouched.
- Android: `aarch64-linux-android` clippy clean (`mp_android`, `mp_player_host`, `mp_mobile_kit`, `mp_physics_2d`, `mp_render_3d`, `m2_arcade`, `m4_hybrid_3d`); `cargo tree -p m2_arcade` confirms 0 references to `mp_render_3d`, `mp_physics_2d`, and `mp_mobile_kit`.
  - `m2_arcade` arm64 release APK: 4,683,258 B (< 5,000,000 B), 4/4 LOAD aligned `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.
  - `m4_hybrid_3d` arm64 release APK: 4,051,554 B (< 5,000,000 B), 4/4 LOAD aligned `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.
- Runtime smoke check (`mp_api35_x86_64` fallback, no phone attached, `-no-window -no-audio -no-boot-anim -gpu off`):
  - `com.mindpalace.m2`: PID `2268` alive before/after tap+swipe, `mWakefulness=Awake`, 12,932 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors.
  - `com.mindpalace.m4`: PID `3311` alive before/after tap+swipe, `mWakefulness=Awake`, 8,327 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors.

### Added (M15.1)

- Lock-free procedural audio synthesis in `mp_audio` (`synth.rs`, `synth_math.rs`): inline `Copy` `VoiceSource` inside the 32-voice `Mixer` (preserving voice-stealing priority for looping music beds), `Waveform::{Sine, Square, Triangle, Saw, Noise}`, `Adsr`, `SynthNote` (NaN/Inf/negative sanitization and `MAX_CLIP_FRAMES` cap), portable 12-TET `midi_to_hz`, `Scale`, `Chord`, `scale_midi`, `chord_midi`, `bake_synth_clip`, and `AudioClock`-synced `play_note` / `play_note_at_frame`.
- Voice-budgeted `ComboPitchLadder` and `CooldownGate` (`mp_audio::ladder`, re-exported via `mp_runtime::prelude`) with ascending semitone clamping, timeout reset, cooldown throttling, and non-finite timestamp guards.
- Nine deterministic procedural SFX presets (`SfxPreset::{Click, Pop, Chime, Win, Fail, Slice, Impact, Ping, Pluck}`), self-contained PCM16 RIFF/WAVE encoder (`encode_wav_pcm16`, round-tripping cleanly through `decode_wav`), and `mp gen sfx [PATH] --preset <csv> --seed <n> --out <dir> --json` with cross-platform path containment and KV-cache-stable project-relative JSON output (`0` `Cargo.lock` diff in Batch 1).

### Added (M15.2)

- Opt-in deterministic zero-allocation 2D rigid-body physics crate `crates/mp_physics_2d` (`0 KB` when unused; depends only on `mp_core` and workspace-pinned `libm = "=0.2.16"`):
  - `ColliderShape::{Circle, Box, ConvexPolygon}` (`MAX_POLY_VERTS = 16`, CCW canonicalization, convexity/degeneracy rejection), `Material2D`, `MaterialPiece`, `composite_body_properties` (parallel-axis inertia), and `polygon_density_properties` (reusing `mp_core::geom::{density_weighted_centroid, signed_area}`).
  - Deterministic SAT narrowphase (`Contact2D`, `ContactManifold`, `collide_bodies` across circle/box/convex pairs with coplanar resting tolerance) and sequential impulse solver (`solve_contact_velocity`, Coulomb friction, Baumgarte `solve_contact_position`, sorted `(BodyId, BodyId)` contacts).
  - `PinJoint2D` (guarded 2x2 effective mass matrix), `GravityWell2D` (`Falloff::{InverseSquare, Linear}`, `MIN_SOFTENING_EPS`), fixed-capacity `PhysicsWorld2D` (`MAX_BODIES = 256`, `MAX_JOINTS = 128`, `MAX_WELLS = 32`, `MAX_CONTACTS = 512`, `state_hash()`), integration tests, and the 12th release zero-allocation suite `crates/mp_physics_2d/tests/zero_allocation.rs`.
- Skill Pack bumped to v28 (`7e0f2f099a6639f1`), preserving `(27, "25175eb7158038ac")` in historical pack recognition.

### Verification (M15)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,210 passed / 0 failed / 0 ignored (150 suites); release workspace tests 1,209 passed / 0 failed / 0 ignored (150 suites) on both toolchains.
- 12/12 release zero-allocation suites pass (19/19 tests, 0 observed Rust heap allocations on both toolchains, including expanded `mp_audio/zero_allocation` and the new 12th suite `mp_physics_2d/zero_allocation`); the three locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`) are unchanged.
- `mp schema digest` is 2,025 B (23 B headroom under 2,048 B, untouched); Skill Pack v28 `7e0f2f099a6639f1`: references 18,264 B CRLF (2,216 B headroom under 20,480 B), pack files 20,195 B CRLF (2,333 B headroom under 22,528 B).
- Live `mp gen sfx` E2E: generated all 9 presets (`click`, `pop`, `chime`, `win`, `fail`, `slice`, `impact`, `ping`, `pluck`) with `--seed 42 --json`; verified 9/9 valid RIFF/WAV files and byte-identical repeat JSON output.
- Android: `aarch64-linux-android` clippy clean (`mp_android`, `mp_player_host`, `mp_mobile_kit`, `mp_physics_2d`, `m2_arcade`, `m4_hybrid_3d`); `cargo tree` confirms 0 occurrences of `mp_physics_2d` in `m2_arcade` and `m4_hybrid_3d` (`0 KB` when disabled).
- `m2_arcade` arm64 release APK: 4,677,242 B (< 5,000,000 B), 4/4 LOAD aligned `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.
- Runtime smoke check (`mp_api35_x86_64` fallback, no phone attached): `com.mindpalace.m2` (`app-x86_64-release.apk` 5,383,319 B) launched cleanly with PID `2100` alive before/after tap+swipe, `mWakefulness=Awake`, 12,952 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors.

### Added (M14.1)

- Deterministic 2D computational geometry under `mp_core::geom` (`segment_intersection`, `point_in_polygon`, `signed_area`, `polygon_centroid`, `density_weighted_centroid`, `clip_polygon_sutherland_hodgman`, `slice_polygon_halfplane`, `polygons_overlap`, `rect_polygon_overlaps`, `triangulate_ear_clip`, `ArcLengthTable`, `catmull_rom_eval`, `cubic_bezier_eval`).
- Swept circle CCD (`sweep_circle_circle`, `sweep_circle_aabb`, `sweep_circle_segment`) and `predict_bounce_path` with deterministic `StableId` tie-breaking in `CollisionWorld::sweep_circle`.
- Zero-allocation `separation_force` and `lane_flow_steering` in `mp_runtime::collision::steering`, with `crates/mp_runtime/tests/zero_allocation_collision.rs` expanded to cover M14.1 geometry, CCD, bounce prediction, and steering.

### Added (M14.2)

- Zero-allocation indexed 2D polygon mesh batch (`PolygonVertex`, `PolygonBatch`, `PolygonPipeline`), ribbons/trails/telegraph arrows/dashed arcs (`push_polyline`, `push_trail`, `push_telegraph_arrow`, `push_dashed_arc`), and vector plotters (`plot_sparkline`, `plot_waveform`, `plot_radar`) in `mp_render_2d`.
- GLES3-safe per-batch `BlendMode2D::{Alpha, Additive, Multiply}` in `QuadInstance`, `QuadBatch`, `QuadPipeline`, and `PolygonPipeline` (with multi-draw buffer sub-allocation offsets so multiple draws in one encoder never clobber), `Depth24PlusStencil8` `StencilMaskTarget` / `MaskMode`, and `Rgba8Unorm` `RevealMaskPass` (clear and persistent fog-of-war modes).
- Added headless GPU pixel proofs `polygon_plotter_pixels.rs` and `blend_mask_reveal_pixels.rs` and expanded `mp_render_2d/tests/zero_allocation.rs`.

### Added (M14.3)

- Compact `Material2d { shader, params: [f32; 16] }` scene component (`mp_schema`, 64-byte uniform block), semantic validation, `mp_tools` containment/size/entry-point checks (`<= 256 KiB`, `fn fs_material`), and lazy GPU WGSL compile validation in `mp validate` (`INVALID_SHADER`, `INVALID_SHADER_PATH`, `SHADER_TOO_LARGE`).
- GLES3-safe `Material2dPipeline` and `Material2dCache` (`mp_render_2d`, preserving the last valid pipeline on invalid reload), `mp_runtime` `Material2d` storage/accessors (`material_shader_refs`, `entity_material`, `set_material_params`), `mp_desktop` shader hot-reload integration, and `material_pixels.rs` / `material_validate.rs` tests.
- Skill Pack bumped to v27 (`25175eb7158038ac`), preserving `(26, "f5df1ed2563de915")` in historical pack recognition.

### Verification (M14)

- Rust 1.96.0 and 1.100.1 (after `54ba60e`): `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,191 passed / 0 failed / 0 ignored (144 suites); release workspace tests 1,190 passed / 0 failed / 0 ignored (144 suites) on both toolchains.
- 11/11 release zero-allocation suites pass (18/18 tests, 0 observed Rust heap allocations, including expanded `mp_runtime/zero_allocation_collision` and `mp_render_2d/zero_allocation`); headless GPU pixel proofs (`polygon_plotter_pixels`, `blend_mask_reveal_pixels`, `material_pixels`) pass in debug and release; the three locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`) are unchanged.
- `mp schema digest` is 2,025 B (23 B headroom under 2,048 B; SHA-256 `ba06a37b1a18bb9ee24c7f713184d0505e9a77a76027fbd0b139ab7a214700e5`).
- Skill Pack v27 `25175eb7158038ac`: references 17,634 B CRLF (2,846 B headroom under 20,480 B), pack files 19,565 B CRLF (2,963 B headroom under 22,528 B).
- Android: `aarch64-linux-android` clippy clean (`mp_android`, `mp_player_host`, `mp_mobile_kit`, `m2_arcade`, `m4_hybrid_3d`).
  - `m2_arcade` arm64 release APK: 4,674,298 B (< 5,000,000 B), 4/4 LOAD aligned `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.
  - `m4_hybrid_3d` arm64 release APK: 4,047,330 B (< 5,000,000 B), 4/4 LOAD aligned `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and base feature gating (`-Expect none`) PASS.
- Runtime smoke check (`mp_api35_x86_64` fallback, no phone attached):
  - `com.mindpalace.m2` (`app-x86_64-release.apk` 5,378,199 B): PID `1920` alive before/after tap+swipe, `mWakefulness=Awake`, 12,632 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors.
  - `com.mindpalace.m4` (`app-x86_64-release.apk` 4,589,695 B): PID `3169` alive before/after tap+swipe, `mWakefulness=Awake`, 8,481 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors.

### Added (M13.1)

- Pure deterministic, zero-allocation grid and topology helpers under `mp_runtime::grid` (re-exported in `mp_runtime::prelude`):
  - `SquareGrid`, `IsoGrid` (`iso_z_layer`, `iso_extruded_pos`, `iso_sort_key`), and axial/cube `HexCoord`/`HexGrid` (`PointyTop`/`FlatTop`, rings, spirals, non-finite/non-positive pick guards).
  - Generation-stamped `GridSearchScratch<N>` (with `u32::MAX` wraparound clearing), `flood_fill`, `connected_components`, `bfs_path`, and deterministic `(f, g, node)` `astar_path`.
  - Fixed-capacity `FixedGraph<MAX_NODES, MAX_EDGES>` (cycle/self-loop detection, deterministic Kahn's `topological_sort`) and `PulseRouter<MAX_PULSES>` (overflow drop counter, deterministic same-tick delivery order).
  - Canonicalized `Polyomino<MAX_CELLS>`, `OccupancyBoard<MAX_CELLS>` (star-adjacency conflicts, row/col/region counts, orthogonal adjacency bitmask), `CardinalDir`/`EdgeSockets`, `edge_matches`, and `build_door_graph`.
- Added `crates/mp_runtime/tests/grid_algorithms.rs` and the 11th release zero-allocation suite `crates/mp_runtime/tests/zero_allocation_grid.rs`.

### Added (M13.2)

- Compact ASCII + legend `Tilemap` and `TileDef` scene components (`mp_schema`), strict validation (`INVALID_TILE_SIZE`, `INVALID_TILEMAP`, `INVALID_TILE_KEY`, `MISSING_TILEMAP_ATLAS`, `UNKNOWN_TILE_CHAR`), asset frame checking (`mp_tools`), and CLI repair hints.
- Batched zero-allocation tilemap renderer `mp_render_2d::emit_tilemap_quads` (128-entry stack ASCII LUT, O(1) view-bounds culling, single `DrawRange` per mode) and deterministic `mp_runtime::tilemap` collision queries (`tile_at`, `is_solid_at`, `query_aabb`, bounded Amanatides-Woo DDA `raycast_solid`, `resolve_aabb_move`) with `GameApp::tilemap_*` wrappers.
- Default `GamePlugin::{levels, solve_level}` hooks (`LevelSpec`, `LevelSolveOutcome`, `LevelFailure`, `evaluate_level`), scoped-thread deterministic `mp_runner::levels::verify_plugin_levels` (panic isolation via `catch_unwind`), and `mp verify-levels [PATH] [--filter] [--jobs] --json`.
- Skill Pack bumped to v26 (`f5df1ed2563de915`), preserving `(25, "df437e6053a2f909")` in historical pack recognition.

### Verification (M13)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,171 passed / 0 failed / 0 ignored; release workspace tests 1,170 passed / 0 failed / 0 ignored on both toolchains.
- 11/11 release zero-allocation suites pass (16 tests, 0 observed Rust heap allocations, including `mp_runtime/zero_allocation_grid` covering M13.1 grid/graph/polyomino and M13.2 tilemap emit/collision); the three locked simulation hashes are unchanged.
- `mp schema digest` is 1,964 B (84 B headroom under 2,048 B; SHA-256 `769eaaf6114c80b280a3a43a5457f4cc87b5ba9e8cbfd26a33f20696a6732b4d`).
- Skill Pack v26 `f5df1ed2563de915`: references 16,828 B CRLF (3,652 B headroom under 20,480 B), pack files 17,779 B CRLF (4,749 B headroom under 22,528 B).
- `mp verify-levels examples/m2_arcade --json` returns `{"failed":0,"failures":[],"ok":true,"passed":0,"total":0}`; `Cargo.lock` has 0 diff.
- Android: `aarch64-linux-android` clippy clean (including `mp_mobile_kit`); `m2_arcade` arm64 release APK 4,664,314 B (< 5,000,000 B), 4/4 LOAD aligned 0x4000, `zipalign -c -P 16 4`, `verifyReleaseApk`, `verifyApk`, `apksigner verify`, and base feature gating all pass.
- Runtime smoke check (`mp_api35_x86_64` fallback, no phone attached): `app-x86_64-release.apk` (5,365,271 B) booted and launched `com.mindpalace.m2` (PID `3204` alive before/after tap+swipe, `mWakefulness=Awake`, 13,517 B PNG, 0 `FATAL EXCEPTION`/`ANR`/`SIGSEGV`/`wgpu` errors).

### Added (M12.10)

- Add opt-in workspace crate `mp_mobile_kit` (`0 KB` when unused; zero third-party
  crates added beyond workspace-pinned `libm`, `serde`, `serde_json`, and zero
  edits to core engine crates, `mp_schema`, `examples/m2_arcade`, or
  `examples/m4_hybrid_3d`).
- Add `AppFlow<S, N>` / `FlowScreen` / `FlowBackAction` LIFO back-stack router
  with modal swallow, `Play -> Pause`, pop, and root `ExitToHome` routing.
- Add zero-alloc `AdPacingPolicy` / `AdPacingConfig` (interstitial cadence,
  45s post-rewarded cooldown, 60s delayed banner, tutorial deferral, retry
  backoff, stale banner reservation timeout, and `AdEventKind::Unknown`
  counter).
- Add typed `AutoResumeSlot` / `decode_versioned_or_migrate` lifecycle
  persistence binding `VersionedSave<T>` to `LifecycleEvent::{Pause, Stop,
  Destroy}`, plus persisted `TutorialSequencer` coordinating `Spotlight` and
  ad deferral.
- Add deterministic zero-alloc 21-weight `Fsrs6` scheduler using
  `libm::{powf, expf}` with full clamping/NaN guards and `w[17..=19]` same-day
  stability updates.
- Add `GhostRecorder` / `MultiAgentTrail`, zero-alloc `ghost_codec`
  (`MPGH` header + IEEE CRC32), deterministic `DraftBag`, bounded `UndoStack`,
  and throttled `HapticRamp`.
- Add 10th release zero-allocation suite `crates/mp_mobile_kit/tests/zero_allocation.rs`
  (`0` observed Rust heap allocations).
- Bump to Skill Pack v25 (`df437e6053a2f909`, appending `(24, "a7e93f2f29e51094")`
  to `HISTORICAL_PACK_DIGESTS`).

### Verification (M12.10)

- Rust 1.96.0 and 1.100.1: `fmt` and workspace `clippy -D warnings` clean; debug workspace tests 1,156 passed / 0 failed / 0 ignored; release workspace tests 1,155 passed / 0 failed / 0 ignored on both toolchains.
- 10/10 release zero-allocation suites pass with 0 observed heap allocations (the nine existing suites plus `mp_mobile_kit`); the three locked simulation hashes are unchanged; `mp schema digest` stays 1,835 B.
- Skill Pack v25 `df437e6053a2f909`: references 18,259 B CRLF (2,221 B headroom under 20,480 B), whole pack 20,190 B CRLF (2,338 B headroom under 22,528 B).
- `Cargo.lock` gains only the local `mp_mobile_kit` package entry; `mp_mobile_kit` is absent from the `m2_arcade` and `m4_hybrid_3d` dependency trees.
- Android: `aarch64-linux-android` clippy clean including `mp_mobile_kit`; `m2_arcade` arm64 release APK 4,639,482 B (< 5,000,000 B), 4 LOAD segments aligned 0x4000, `zipalign -c -P 16 4`, `verifyReleaseApk`, `verifyApk`, `apksigner verify` and base feature gating all pass. Runtime smoke unchanged (no runtime, render or host edits).

### Fixed (M12.10)

- Shot spec paths that are rooted, backslash-rooted or drive-prefixed (`/x`, `\x`, `C:\x`) are now rejected as non-relative consistently on every platform.

### Added (M12.9)

- Add `mp snap --matrix` (`mp_tools::snap_matrix`, `mp_cli`, `mp_runner`)
  auditing 4 phone profiles (`phone_9_16`, `phone_9_20`, `phone_9_20_scale_112`,
  `phone_9_20_banner_150`) across 6 violation kinds (`overlap`, `clipped`,
  `offscreen`, `banner_collision`, `touch_target_too_small` at 48dp via
  `canvas_to_physical_scale`, and alpha-composited `low_contrast_wcag`).
- Add repeatable `mp snap --query` (`mp_tools::snap_query`, `mp_cli`,
  `mp_runner`) for deterministic unary/binary spatial assertions over named UI
  widgets, texts, and scene entities.
- Add 3-tier perception ladder (`mp_tools::png_ops`, `mp_tools::snap_perception`,
  `mp_cli`, `mp_runner`): CPU-only `--ascii` (40x24 grid + legend) and `--dom`
  (semantic tree), plus `--crop <widget|x,y,w,h>`.
- Add `mp snap --diff <a.png> <b.png>` with optional `--scene`
  `affected_entities` intersection in image pixel space.
- Add `mp fuzz` (`mp_tools::fuzz`, `mp_cli`, `mp_runner`) deterministic
  headless monkey with `panic`/`nan_transform`/`nan_camera`/`stuck_modal`
  detectors and bounded binary ddmin shrinking (`<= 64` probes).
- Add single-process compound verification pipeline (`mp verify --spec` /
  `mp batch`) with RFC-6902 patch, atomic rollback, `--dry-run`, compact
  pass envelope, and first-root-cause failure reporting.
- Add `crates/mp_cli/tests/kv_cache_stability.rs` and
  `crates/mp_cli/tests/token_benchmark.rs`.
- Bump to Skill Pack v24 (`a7e93f2f29e51094`, appending `(23, "eb3d63b45c4a98d9")`
  to `HISTORICAL_PACK_DIGESTS`).

### Fixed (M12.9)

- Remove 120-character truncation in `mp_cli::validate_hints`, add
  `ScreenSpace`, `clip_rect`, `z_layer`, `prefabs`, and `instances` to
  `valid_fields_for`, and add repair hints for all 6 prefab error codes.
- Fix eager subtraction overflow in `mp_tools::png_ops::diff_rgba` on
  identical images by switching `.then_some(...)` to lazy `.then(|| ...)`.

### Verification (M12.9)

- Container Linux gates (`MP_REQUIRE_JAVA=1`, `-j 1`, `--test-threads=1`):
  - Rust `1.96.0`: `fmt --check` and `clippy --workspace --all-targets --locked -- -D warnings` pass; debug `1,140` passed / `0` failed; release `1,139` passed / `0` failed.
  - Rust `1.100.1`: `clippy --workspace --all-targets --locked -- -D warnings` pass; debug `1,140` passed / `0` failed; release `1,139` passed / `0` failed.
  - 9/9 release zero-allocation suites (`13` tests, `0` heap bytes); 3 locked simulation hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`); `mp schema digest` = `1,835 B`.
  - Token benchmark (`token_benchmark`): `2,683 B` (`~670` approx tokens) across 7-step session; `verify_batch` envelope `54 B` (`~13` tok).
  - Skill Pack v24 (`a7e93f2f29e51094`): `references/*` `18,007 B` CRLF (`2,473 B` headroom under `20,480 B`), total `19,938 B` CRLF (`2,590 B` headroom under `22,528 B`).
- Host Android gates: `aarch64-linux-android` Clippy pass; `examples/m2_arcade` `arm64-v8a` release APK `4,639,482 B` (`< 5,000,000 B`), `4/4 LOAD` at `0x4000`, `zipalign -c -P 16 4`, `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify`, and `verify-feature-gating.ps1 -Expect none` all pass. Runtime device/emulator smoke check skipped as unchanged (zero runtime/render/host/Android edits).

### Added (M12.8)

- Batch 1 (`C1–C5`): name-addressed UI mutations (`ui_set_{label,toggle,slider,
  scroll_offset,modal_open,visible,disabled}`), `ScreenSpace` opt-out and
  `ShapeSdf.clip_rect`, rich widgets (`progress_bar`, `gauge`, `badge`,
  `radial_dial`, `grid`) with `WidgetEvent::DetentTick` haptics, world-anchored
  UI pins and callouts, and fixed-capacity `StrokeBuffer` sweep events.
- Add containment-checked `GameApp::load_data_bytes` / `load_data_bytes_capped`
  (4 MiB ceiling `MAX_DATA_BYTES` / `MAX_DATA_ASSET_BYTES`) backed by
  `AssetSource::read_bytes_limited` and `FsAssetSource` metadata/stream caps.
- Add opt-in foreground-only clipboard read and single-line soft-keyboard IME
  bridge across wire IDs `0x004A–0x004E` (61 assigned IDs total), bounded
  zero-alloc idle queues in `mp_runtime`, `mp_android` router/dispatch,
  `mp_player_host` forwarding, desktop parity drain, and `InputBridgeHelper.java`
  (zero new Android permissions, Android 10+ window-focus gate, zero clipboard
  logging) with compiled Java 21 harness coverage.
- Add compact tabular prefab instancing (`PrefabDef`, `InstanceTable`,
  `validate_prefabs`, `expand_prefab_instances`) with deterministic expansion
  and strict arity, field, type, duplicate-row, and duplicate-ID validation.
- Add standalone `mp new --genre arcade|puzzle|grid|card` starter skeletons
  (with `grid` using compact tabular prefabs).
- Bump to Skill Pack v23 (`eb3d63b45c4a98d9`, appending `(22, "2529117f38b85996")`
  to legacy pack history): `references/*` = `17,596 B` CRLF (`2,884 B` headroom
  under `20,480 B`), total pack = `19,527 B` CRLF (`3,001 B` headroom under
  `22,528 B`).

### Fixed (M12.8)

- Report dynamically mutated UI state accurately in `mp snap --json` and
  `mp snap --shots --json`: `prepare_ui` applies `app.ui_mutations()` before
  layout, `diagnose_ui` skips hidden widgets and closed-modal subtrees, and
  `UiWidgetDiag` exposes optional `name`, `disabled`, and `open` fields.

### Verification (M12.8)

- Container Linux gates (`-j 1`, `--test-threads=1`, `MP_REQUIRE_JAVA=1`):
  - `cargo fmt --all -- --check`: PASS.
  - `1.96.0`: Clippy `--workspace --all-targets --locked -- -D warnings` PASS
    (0 warnings); debug `1,109` passed, `0` failed; release `1,108` passed,
    `0` failed.
  - `+1.100.1`: Clippy `--workspace --all-targets --locked -- -D warnings` PASS
    (0 warnings); debug `1,109` passed, `0` failed; release `1,108` passed,
    `0` failed.
  - Release zero-alloc suites: `9/9` suites (`13` tests), `0` heap bytes.
  - Locked simulation hashes intact: `ed1947465865795a`, `f55156021c8928ca`,
    `04f1d8d81584f121`.
  - Raw `mp schema digest`: `1,835 B` (`213 B` headroom under `2,048 B`),
    SHA-256 `013fcf7fe7c885456b800bb9c8bf0e1893a46bb2455a6809f405926f2ed538ae`.
  - Live E2E: `mp new --genre` + `mp validate` PASS for all 4 genres;
    `mp snap --shots` on `grid` produced `phone.png` (`1080x1920`, `20K`) and
    `feat.png` (`1024x500`, `7.5K`, `hide_ui: true`), `state_hash`
    `b9483765f65a38f6`.
- Host Android gates (JDK 21, NDK `28.2.13676358`):
  - `arm64-v8a` Clippy (`-D warnings`) PASS; host JDK 21 harness PASS
    (`android_adapters` 35/35, `android_hardening` 10/10,
    `android_payload_limits` 5/5, `android_snapshot_policy` 3/3).
  - `examples/m2_arcade` `arm64-v8a` release APK: `4,639,482 B`
    (`< 5,000,000 B`, `360,518 B` headroom), `4/4 LOAD` at `0x4000`,
    `zipalign 16KB PASS`, `:app:verifyReleaseApk`/`:app:verifyApk` PASS,
    `apksigner OK`, `verify-feature-gating.ps1 -Expect none` PASS.
  - `examples/m4_hybrid_3d` `arm64-v8a` release APK: `4,046,434 B`,
    `4/4 LOAD` at `0x4000`, `zipalign 16KB PASS`,
    `:app:verifyReleaseApk`/`:app:verifyApk` PASS, `apksigner OK`,
    `verify-feature-gating.ps1 -Expect none` PASS.
  - Emulator smoke (`mp_api35_x86_64`, `-gpu off`, `x86_64` release APKs;
    physical phone not attached): `com.mindpalace.m2` (PID `2025`, `16,027 B`
    PNG screencap, `0` critical logcat errors) and `com.mindpalace.m4` (PID
    `3448`, `8,444 B` PNG screencap, `0` critical logcat errors) both stayed
    alive through tap/swipe input.

### Fixed (M12.6)

- Clamp and separate camera projection from screen shake: add
  `CameraRig::unshaken_view` and `world_to_screen_unshaken`, route
  `screen_to_world_unshaken` through them, and keep hit-testing stable while
  trauma decays.
- Give swipes their own window: `GestureConfig::swipe_max_ticks` (default 36)
  replaces the tap window for swipe detection, so a deliberate 300-400 ms swipe
  still emits `GestureKind::Swipe` while a tap keeps its short window.
- Cancel instead of retargeting: when a captured UI widget disappears mid-drag
  the runtime now sends `TouchPhase::Cancel` to that widget and releases the
  capture, and a failed layout walk clears cached rects, the cache key and the
  partial output so the next pass rebuilds.
- Fix scissor and clip geometry: `ScissorRect::from_rect` rejects non-finite
  rects, clamps to the target and rounds with `ceil(right) - floor(left)`, and
  UI hit-testing uses the canvas-space `CanvasClip` instead of a pixel-space
  `ScissorRect` so clip and scissor no longer disagree.
- Recover from device loss and format changes: `RenderManager` reports
  `ReconfigureOutcome::{Unchanged, FormatChanged, DeviceLost, Failed}` through
  `FrameStatus`, `Renderer3D` latches a failed target format instead of
  retrying every frame and falls back to a clear-only pass, negative sprite
  scales are normalized with `abs()` before the model matrix, and missing
  glyphs advance by `size_px * 0.25` instead of collapsing to zero.
- Harden Android release inputs and Back handling: `quit_on_back` (default
  `false`) selects `FINISH_ACTIVITY` over `EXIT_TO_HOME`, banner load failures
  now emit `load_error` on `BANNER_EVENT` instead of a silent drop, and release
  builds reject sample AdMob/Play Games/LevelPlay ids unless
  `--allow-debug-signing` is set for a local, non-published build.

### Added (M12.7)

- Add in-game screenshot capture: `ScreenshotRequest` / `ScreenshotCapture` /
  `ScreenshotReply` with `ScreenshotAction::{MemoryOnly, Save, Share,
  SaveAndShare}` on bounded queues, `GameApp::{request_screenshot,
  take_screenshot_request, take_screenshot, screenshot_replies}`, offscreen
  RGBA readback via `mp_render::{capture_offscreen_rgba, clear_color_pass}`,
  desktop PNG output via `mp_desktop::screenshot::{sanitize_label, output_path,
  save_png, encode_png_rgba}` bound to `F12`, and Android `MediaStore` /
  `FileProvider` save and share through `ScreenshotHelper` on
  `SCREENSHOT_HANDLE (0x0048)` / `SCREENSHOT_RESULT (0x0049)` with zero extra
  permissions.
- Add `mp snap --shots <spec.json>` batch store screenshots: `ShotsSpec` /
  `ShotEntry` / `ResolvedShot` in `mp_tools::shots` with `MAX_SHOT_TICKS`,
  `MAX_SHOT_DIMENSION = 16_384`, `STORE_PRESETS` and `resolve_preset` for the
  five Play Console sizes (`play-phone-1080x1920`, `play-phone-1080x2340`,
  `play-tablet-7-1200x1920`, `play-tablet-10-1600x2560`,
  `play-feature-1024x500`), strict project-root path resolution, unique
  1-80 character names, per-shot `hide_ui` / `safe_area` / `tick` / `seed` /
  `date` / `input`, and a `{ok, spec, count, shots}` JSON summary that fails
  with exit `1` when a shot renders blank. Compiled games forward the spec to
  their host binary.

### Verification (M12.6 + M12.7)

- On each of Rust `1.96.0` and `1.100.1`, 1,039 workspace tests passed in the
  default profile and 1,038 passed in release (0 failed, 0 ignored;
  `MP_REQUIRE_JAVA=1`). All 12 release tests across nine zero-allocation
  suites passed with zero observed Rust heap allocations. `cargo fmt --all --
  --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings` passed on both toolchains; `Cargo.lock` is unchanged.
- Locked simulation hashes `ed1947465865795a`, `f55156021c8928ca` and fresh
  `04f1d8d81584f121` matched; raw `mp schema digest` stayed at 1,712 bytes;
  Skill Pack v22 (`2529117f38b85996`) ships with v21 (`64ebdba04971f259`)
  retained for legacy recognition.
- Live `mp snap --shots` rendered two presets of `examples/m2_arcade` into
  non-blank PNGs: phone `play-phone-1080x1920` 1080x1920 at 55,085 B and
  tablet `play-tablet-7-1200x1920` with `hide_ui` 1200x1920 at 56,091 B, both
  `ok: true` with matching `width`/`height`/`hide_ui`, and a rejected shot
  name exited `1`.
- Host Android gates passed on Rust `1.96.0` (NDK `28.2.13676358`, JDK 21):
  `cargo ndk -t arm64-v8a clippy -p mp_android -p mp_player_host -p m2_arcade
  -p m4_hybrid_3d --locked -- -D warnings` passed; `arm64-v8a` release APKs
  built cleanly with debug signing for `m2_arcade` (4,575,738 B,
  `< 5,000,000 B`) and `m4_hybrid_3d` (4,045,794 B), each passing `4 LOAD` at
  `0x4000`, `zipalign -c -P 16 4`, `apksigner verify` (v2), and
  `verify-feature-gating.ps1 -Expect none`.
- Runtime smoke ran on the `mp_api35_x86_64` API 35 emulator fallback (no
  physical phone attached) booted with `-gpu off` because the host
  `swiftshader_indirect` path segfaulted, using the `x86_64` `m2_arcade`
  release APK (5,243,415 B): `com.mindpalace.m2` stayed awake and focused
  (PID 3381) and rendered non-blank 320x640 frames (964 and 935 colours)
  before and after injected tap/swipe, with 0 `FATAL EXCEPTION`, `ANR`,
  `SIGSEGV`, or `wgpu` validation errors in `logcat`, then shut down cleanly.

### Fixed (M12.5)

- Prioritize root-cause Gradle and compiler failure lines over generic
  `> Task` progress lines in `build_log::error_excerpt`, sanitizing ANSI
  escapes and carriage-return progress rewrites before marker matching and
  backfilling remaining excerpt slots from the tail of the log.
- Sort Android `build-tools` directories numerically (stable releases above
  pre-releases) via `android_toolchain::build_tools_dirs` when locating
  `zipalign`, reusing shared SDK discovery.
- Restrict `mp test` / `mp check` toolchain-failure heuristics to pre-test
  `stderr` when no tests ran, so test panics mentioning `"is not installed"`
  exit `1` instead of `4`.
- Route entity metadata fields `.id` and `.name` directly to
  `/root_entities/<idx>/id|name` in `mp scene set` while keeping edits
  single-target and fail-closed with byte preservation on validation errors.
- Export shared `mp_runtime::MAX_SIM_TICKS` (`1,000,000`) and enforce it on
  `mp sim --ticks`, `mp snap --tick`, `mp_runner`, and `mp_player`.
- Reject missing, flag-like, invalid, and unknown arguments in `mp_player`
  with exit `1` instead of silently falling back to defaults.
- Validate scene effect definitions (`flipbooks`, `tweens`,
  `particle_emitters`, `transitions`) against assigned entity IDs and
  numeric/color bounds in `mp_schema` (with matching CLI validation hints),
  leaving the raw scene schema digest unchanged at 1,712 bytes.
- Separate glyph rasterization failures from legitimate no-ink spaces in font
  baking (`GlyphRaster`), recording failed glyphs in `BakeReport.missing`
  instead of emitting invisible zero-size glyphs.
- Consolidate Skill Pack byte-budget ceilings into a single shared CRLF-aware
  test module (`REFERENCE_MAX = 6,144`, `REFERENCES_TOTAL_MAX = 20,480`,
  `PACK_TOTAL_MAX = 22,528`), isolate test temp directories with `AtomicUsize`
  and pre-cleanup, and fail `scripts/stress-lock-unlock.ps1` if the app PID
  changes across lock/unlock cycles.

### Verification (M12.5)

- On each of Rust `1.96.0` and `1.100.1`, 1,018 workspace tests passed in the
  default profile and 1,017 passed in release (0 failed, 0 ignored;
  `MP_REQUIRE_JAVA=1`). All 12 release tests across nine zero-allocation
  suites passed with zero observed Rust heap allocations. `cargo fmt --all --
  --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings` passed on both toolchains; `Cargo.lock` is unchanged.
- Locked simulation hashes `ed1947465865795a`, `f55156021c8928ca`, and fresh
  `04f1d8d81584f121` matched; raw `mp schema digest` stayed at 1,712 bytes;
  Skill Pack v21 (`64ebdba04971f259`) and all seven templates are unchanged.
- PowerShell AST parsing passed for `scripts/stress-lock-unlock.ps1` (0 parse
  errors).
- Host Android gates passed on Rust `1.96.0` (NDK `28.2.13676358`, JDK 21):
  `cargo ndk -t arm64-v8a clippy -p mp_android -p mp_player_host -p m2_arcade
  -p m4_hybrid_3d --locked -- -D warnings` passed; `examples/m2_arcade`
  `arm64-v8a` release APK built via `mp build android` (4,574,210 B,
  `< 5,000,000 B`), passing `4 LOAD` at `0x4000`, `zipalign -c -P 16 4`,
  `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify` (v2), and
  `verify-feature-gating.ps1 -Expect none`. Device/emulator runtime smoke
  checks were skipped as unchanged for this pure CLI/tools/schema/scripts
  milestone.

### Fixed (M12.4)

- Cap `MemoryStorage` with explicit quotas (`MAX_STORAGE_KEYS = 256`,
  `MAX_VALUE_BYTES = 1_048_576`, `MAX_TOTAL_BYTES = 16_777_216`, `with_limits`,
  `total_bytes`, `rejected_writes`, `StorageError::Io`) so a runaway game cannot
  grow the save store without bound, and make the key cap correct for
  zero-length values by testing key presence rather than length.
- Drop the oldest samples instead of the newest in `TouchBuffer`
  (`dropped()`, `GameApp::dropped_buffered_touches`) so hitstop keeps the most
  recent input, clear gestures in `clear_buffered_touches`, and cancel Android
  pointers on lifecycle loss, after the event loop, and on duplicate `Down`
  so no touch is ever left stuck.
- Unify the particle pool on a single `FxState` owner with O(1) `alive` and
  `clear()`, guard emitters against non-finite parameters, and add portable
  `mp_core::sinf` / `sin_cos_rad` so `quad::model`, `sdf_ext`, camera rotation
  and demo motion produce identical results on every target.
- Transform 3D normals by the inverse-transpose model matrix
  (`normal_matrix_from_model`, `ObjectUniform::set_model`, a 144-byte uniform
  with `normal_matrix`, and WGSL `normal_col0/1/2` + `safe_normalize`) so
  non-uniform and mirrored scales light correctly instead of skewing normals.
- Fix desktop preview layering and input: overlays take an explicit canvas
  (no guessed `DEFAULT_CANVAS`), safe-area bands are corner-safe, debug
  overlays draw above the styled UI, `UiPreview` re-lays out before hit-testing
  and refreshes its font on asset revision, `--phone-frame` supplies default
  portrait insets when the host reports none, minimized windows skip the frame,
  and off-canvas presses are dropped while drags clamp to the canvas.

### Verification (M12.4)

- On each of Rust `1.96.0` and `1.100.1`, 1001 workspace tests passed in the
  default profile and 1000 passed in release. All 12 release tests across nine
  zero-allocation suites passed with zero observed Rust heap allocations.
  `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --locked -- -D warnings` passed on
  both toolchains; `Cargo.lock` is unchanged.
- Locked simulation hashes `ed1947465865795a`, `f55156021c8928ca` and fresh
  `04f1d8d81584f121` matched; raw `mp schema digest` stayed at 1,712 bytes;
  Skill Pack v21 (`64ebdba04971f259`) and its seven templates are unchanged.
- Host Android gates passed on Rust `1.96.0` (NDK `28.2.13676358`, JDK 21):
  `cargo ndk -t arm64-v8a clippy -p mp_android -p mp_player_host -p m2_arcade -p m4_hybrid_3d --locked -- -D warnings`
  passed; base `arm64-v8a` release APKs built cleanly with debug signing for
  `m2_arcade` (4,571,394 B, `< 5,000,000 B`) and `m4_hybrid_3d` (4,028,266 B),
  each passing `4 LOAD` at `0x4000`, `zipalign -c -P 16 4`,
  `:app:verifyReleaseApk`, `:app:verifyApk`, `apksigner verify` (v2), and
  `verify-feature-gating.ps1 -Expect none`.
- Runtime smoke checks ran on the `mp_api35_x86_64` API 35 emulator fallback
  (no physical phone attached) with matching `x86_64` release APKs:
  `com.mindpalace.m2` (5,238,815 B, PID 3540, 155 colors) and
  `com.mindpalace.m4` (4,570,503 B, PID 4087, 66 colors) both rendered
  non-blank awake frames with 0 `FATAL EXCEPTION`, `ANR`, `SIGSEGV`, or `wgpu`
  validation errors in `logcat`, and shut down cleanly.

### Fixed (M12.3)

- Guard Android JNI teardown and lifecycle races (`ACTIVE_SESSION` atomic
  check, `EngineShim.nativeLock` + `emitNative` + `postUi` activity-state
  guards, `Consumer`-snapshot dispatchers, `TerminateWindow` clearing pending
  `init_window`, non-zero surface dimension checks, surface teardown before
  `jni::teardown`, full `active_pointers` clear on `Cancel`/`Pause`/`Stop`/
  `FocusLost`, and bounded `Router` completion FIFO).
- Harden Google Play Billing and Play Games Services v2 response handling
  end-to-end: main-thread setup/disconnect serialization, immediate `destroy()`
  guarding, preserved `productCache` on failed re-queries, empty ID/token
  validation, `purchaseToken` log redaction, non-null `taskError` (`"canceled"`
  on canceled tasks), `snapshotRead` payload preflight, `mp_platform` null-safe
  wire decoders + `BillingReply::is_ok`, and zero-alloc-when-idle `mp_runtime`
  + `mp_player_host` Billing/Play Games request & reply queues.
- Add UI text & image validation gates: `find_frame` skips zero-size/missing
  frames across atlases, `validate_ui` checks `WidgetDef::Image` (`EMPTY_FRAME`,
  `EMPTY_ASSET_PATH`, `INVALID_COLOR`), all 9 `UiThemeDef` colors, and
  `WidgetDef::Text` size `(0, 4096]`, `mp_tools` validates UI `Image` frames,
  atlas frame bounds, and font `line_height`, and `diagnose_ui` measures
  `TextSlot`s and warns on unresolved `Image` widgets.
- Upgrade grep-only Android contract tests to a single-compile JDK 21 harness
  (`android_java_harness`) compiling and executing all 13 template `.java`
  files against lightweight Android/SDK stubs under `MP_REQUIRE_JAVA=1`.

### Verification (M12.3)

- On both Rust `1.96.0` and `1.100.1` inside the Linux container with
  `MP_REQUIRE_JAVA=1`, `cargo fmt --check`, `cargo clippy --workspace
  --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`
  passed (`974` debug on `1.96.0` & `1.100.1`; `973` release on `1.96.0`;
  9/9 release zero-alloc suites; locked hashes `ed1947465865795a`,
  `f55156021c8928ca`, `04f1d8d81584f121`; `1,712 B` schema digest; Skill Pack
  v21 `64ebdba04971f259`; `Cargo.lock` unchanged).
- Host Android gates passed: `cargo +1.96.0 ndk -t arm64-v8a clippy`, host
  JDK 21 `MP_REQUIRE_JAVA=1` Java harness suites (`51` tests), `m2_arcade`
  (`4,571,394 B` arm64 APK, `4/4 LOAD` at `0x4000`, `zipalign -c -P 16 4`,
  `:app:verifyReleaseApk`, `apksigner verify`, `verify-feature-gating.ps1 -Expect none`),
  `m4_hybrid_3d` (`4,027,114 B` arm64 APK), and a physical Android device
  smoke test (live PID `26514`, clean `logcat`, non-blank `screencap`).

### Fixed (M12.2)

- Declare `INTERNET` and `ACCESS_NETWORK_STATE` in the `play-games` Android
  feature manifest overlay (template and `m2_arcade` shell) while keeping base
  `main/AndroidManifest.xml` free of network permissions.
- Remove the half-texel inset in `mp_render_2d::frame_uv` so sprite and
  nine-slice UVs match `glyph_uv` and 1×1 frames stay non-degenerate.
- Replace dense `Vec` texture storage and `truncate_textures` with sparse-safe
  `BTreeMap<u32, TextureSlot>` + `retain_texture_slots` in `Renderer2D` and a
  single monotonic `TextureSlotAllocator` in `mp_runtime` so retired slot IDs
  are never silently reused across reloads or scene transitions.
- Add `--date <YYYY-MM-DD>` to `mp snap` (defaulting to `[sim].default_date`
  then `2026-01-01`, and forwarded by `mp check`) so `state_hash` matches
  `mp sim` across UTC midnight; compare `mp snap` frames against
  `app.background_srgb8()` (±1 sRGB unit) so uniform non-clear frames pass
  while clear-only frames still write `--out` and exit `1`.
- Preserve runtime-spawned entities across `GameApp::reload_scene` via
  `scene_owned: BTreeSet<StableId>` (swapped with `SceneState` and rejecting
  ID collisions atomically), reject a second same-frame `push_scene`/`pop_scene`
  with `false`, and validate `GestureConfig` thresholds in
  `GestureRecognizer::new` and `bool`-returning `set_config` /
  `set_gesture_config`.

### Verification (M12.2)

- On each of Rust `1.96.0` and `1.100.1`, 960 workspace tests passed in the
  default profile and 959 passed in release. All 12 release tests across nine
  zero-allocation suites passed with zero observed Rust heap allocations.
  `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --locked -- -D warnings` passed on
  both toolchains; `Cargo.lock` is unchanged.
- Locked simulation hashes `ed1947465865795a`, `f55156021c8928ca` and fresh
  `04f1d8d81584f121` matched; raw `mp schema digest` stayed at 1,712 bytes.
- Host Android gates (NDK `28.2.13676358`, `cargo-ndk 4.1.2`, `arm64-v8a`
  Clippy, `:app:verifyReleaseApk`, `zipalign -c -P 16 4`, `4/4 LOAD` at
  `0x4000`, `apksigner verify`, and `verify-feature-gating.ps1`) passed on
  `m2_arcade` (`4,570,418 B`, `release_signing=debug-fallback`, no network
  permissions) and `m4_hybrid_3d` (`4,029,210 B`), plus a temporary
  `play-games`-only release APK (`4,677,307 B`, `INTERNET` and
  `ACCESS_NETWORK_STATE` present).

### Added (M12.1)

- `CameraView::fit_design` in `mp_render_2d` centers a fixed design space with
  letterbox or pillarbox margins without shader or uniform changes.
- `mp_render` re-exports `Color` and adds `capture_validation`,
  `first_gpu_error` and `take_gpu_error` to latch uncaptured wgpu errors.
- Android Gradle shells add `:app:verifyApk` (with `verifyDebugApk` and
  `verifyReleaseApk`) to reject corrupt ELF headers, truncated section headers,
  out-of-bounds `PT_LOAD` segments, exact 1 MiB truncations and missing `.so`
  entries under `lib/`.

### Fixed (M12.1)

- Capture wgpu uncaptured errors instead of dropping the first validation
  failure; re-export `Color` from `mp_render`.
- Allow single-ABI release APKs: `mp build android --release --abi arm64-v8a|x86_64`
  now succeeds; `--aab` still requires `--abi all`. Publish skill pack v21
  (`64ebdba04971f259`); legacy v20 recognition requires both version 20 and
  digest `8ed991603807e071`, rather than its header alone.

### Verification (M12.1)

- On each of Rust `1.96.0` and `1.100.1`, 946 workspace tests passed in the
  default profile and 945 passed in release. All 12 release tests across nine
  zero-allocation suites passed with zero observed Rust heap allocations.
  `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --locked -- -D warnings` passed on
  both toolchains; `Cargo.lock` is unchanged.
- Locked simulation hashes `ed1947465865795a`, `f55156021c8928ca` and fresh
  `04f1d8d81584f121` matched; raw `mp schema digest` stayed at 1,712 bytes.
- Android host gates (SDK/NDK `28.2.13676358`, `cargo-ndk`, device) were
  environment-deferred in this run; the M11.5.9 artifact rows below remain the
  last measured APK/AAB sizes.

### Fixed (M11.5.9)

- Let uncaptured pointer moves and releases reach gameplay unless a modal
  consumes them. Derive scroll inertia from touch timestamps, including
  button-to-scroll handoff, and validate scene camera zoom in `0.01..=1024.0`.
- Include standard failure fields in divergent `mp diff --json` reports.
  Reject unknown cloud-save commit policies before opening a snapshot;
  missing or null policies retain the default automatic policy.
- Bound Android storage payloads before hex encoding while preserving the
  affected key in oversized-value failures.
- Reconcile render formats at draw entry. Poll depth validation without
  blocking, retain clear/overlay fallback behavior after validation failure,
  and clear desktop preview batches when the authored UI disappears.
- Restore music stream ownership even when the command queue is full, preserve
  decode errors, and sample the discard boundary once per audio callback.
  Distinguish AAudio stop-request failures from stop-wait failures before close.
- Clarify that successful scene reloads clear pending input. Publish skill pack
  v20 (`8ed991603807e071`); legacy v19 recognition requires both version 19
  and digest `2929876d354a8082`, rather than its header alone.

### Verification (M11.5.9)

- On each of Rust `1.96.0` and `1.100.1`, 926 workspace tests passed in the
  default profile and 925 passed in release. All 12 release tests across nine
  zero-allocation suites passed with zero observed Rust heap allocations.
- Both Android builds reported `release_signing=debug-fallback`. These locally
  debug-signed artifacts are unsuitable for publishing. Both `arm64-v8a` APKs
  passed `zipalign -c -P 16 4` with `4/4` ELF `LOAD` segments at `0x4000`.

| Example | `arm64-v8a` APK | AAB | Symbols |
|---|---|---|---|
| `m2_arcade` | 4,572,370 B | 9,003,116 B | 4,005,710 B |
| `m4_hybrid_3d` | 4,030,266 B | 7,823,234 B | 3,423,728 B |

### Fixed (M11.5.8)

- Use the queried subscription offer at checkout. Reject unsupported manual
  cloud-save commits before opening a snapshot. Release failed ad loads and
  replaced banners, and isolate JNI teardown by session generation.
- Discard only the stopped track's queued samples. `GameApp::stop_music` now
  returns a `Result` so callers can handle a full audio command queue.
- Rebuild pipelines on surface format changes while retaining GPU resources.
  Avoid blocking validation during depth creation and preserve the intended
  clear or overlay when depth creation fails. Set the clear colour through
  `FrameContext` following removal of `Renderer3D::clear_color`.
- Apply inclusive camera zoom bounds, integrate scroll travel across frame
  rates and clear stale input after successful scene reloads.
- Validate flipbook frames, bound atlas traversal and cap validation errors.
  Complete JSON failure reports and report preview startup and runtime errors.

### Fixed (M11.5.7)

- Route music through master and Music controls, recover from nonfinite gains,
  and keep delayed audio stops from clearing a replacement stream.
- Deliver late ad rewards once, close Play Games snapshots on failure and
  guard Android callbacks during activity replacement. JNI rejects payloads
  over 16 MiB before copying them.
- Check GPU texture limits, retain compatible surface formats and use the
  frame clear color for the first 3D stage. Fix modal scrolling, layout cache
  reuse, stale player UI and preview shader loss after reload.
- Defer newly registered fixed systems to the next tick, refresh reload
  revisions and distinguish missing state fields from explicit nulls.
- Validate animation values, scene paths, atlas borders and delegated JSON.
  Measure the companion ARM64 APK for base Android bundle builds.

### Fixed (M11.5.6)

- Resolve equivalent Windows asset roots and validate the output format,
  channel count and sample rate negotiated by AAudio before playback.
- Clear stale scene input and motion handles, reclaim finished animations,
  and reject invalid flipbook rates and tween parameters.
- Keep modal scrolling above the card and below toasts. Correct automatic
  UI dimensions, text sizing and input ownership for overlays.
- Preserve Android storage completions and audio focus under SDK load.
  Guard delayed focus requests while paused and report ad initialization,
  load and presentation failures at the stage where they occurred.
- Validate derived Android package IDs before scaffolding, honor `--no-trim`
  for directory atlases and report texture byte-count overflow as a validation error.

### Fixed (M11.5.5)

- Guard Android bridge teardown and stale callbacks, reset JNI session events,
  silence the Rust 1.100 JNI macro deprecation,
  serialize Android Keystore key creation, and exclude secure storage from backup.
  Enforce the clipped native-ad minimum size and release completed lifecycle state.
- Preserve a distinct storage failure reply for unsupported operations and I/O
  errors instead of reporting them as malformed payloads.
- Restore desktop preview surfaces and graphics after resume while preserving
  the last valid shader. Validate Java package IDs and safely escape single-pass
  scaffold substitutions for Kotlin and XML.
- Fail the 16 KB gate on `llvm-readelf` errors, probe `zipalign` through PATH,
  recognize UMP markers in both debug and R8-minified APKs, and write runner
  state dumps only after expectation checks pass.

### Added and fixed (M11.5.4)

- Route six-format ads and consent through GameApp and PlayerHost, with bounded
  request queues, terminal-priority replies, readable state snapshots, a resume
  latch and retained physical surface size. Enforce one terminal completion per
  adapter load/full-screen show and refresh consent after UMP forms close.
- Contain manifest/icon/asset paths, serialize scaffold names as TOML, reject
  controls and malformed UTF-8 hex colors, preserve raw cargo failures and array
  element spans. Report dropped colliders, cancel interrupted drags, guard stable
  ID exhaustion and index consistency, throttle stalled frames, pin Gradle's
  checksum and cross-check Android with Clippy.
- Publish skill pack v19 with the PlayerHost API; align documentation on 9/9
  allocation suites, determinism boundaries and the base APK ceiling
  `< 5,000,000 B (~4.77 MiB)`.
- Verification: 721 workspace tests pass on Rust 1.96.0. Fresh base arm64 APK
  is 4,546,306 B with 4/4 LOAD segments at 0x4000, clean 16 KB zip alignment
  and no optional SDK classes. AdMob 25.5.0 R8 and LevelPlay 9.6.0 + UnityAds
  compile; disposable-emulator gameplay, storage and Back checks pass.

### Fixed (M11.5.3)

- Release the full-screen ad latch if an SDK show throws or the adapter is
  destroyed. Pause/resume visible banner refresh on host lifecycle changes.
  Place native overlays within game content bounds, report shown after layout,
  preserve placement on hide and silently ignore unsupported LevelPlay hide.
- Enforce full Rust/Java message-ID parity and reject unassigned wire IDs.
  Retain the last valid surface size for safe-area conversion during rotation.
- Preserve chained timeline completion and instant endpoints at boundaries;
  resolve overlapping writes by time and count timeline generation overflow.
- Release animation render slots on clear, skip invalid flipbook frame indices,
  retain camera framing through transient invalid viewports and converge exactly.
  Validate scene files directly in the project root without scanning unrelated folders.
- Clarify fixed-tick spring stepping, snap target reset, whole-timeline stagger,
  shared flipbook capacity and event clearing on paused ticks. Pack v18 is unchanged.

### Added (M11.5.2)

- Expose physical/canvas scale and rectangle conversion helpers, including
  letterbox offsets, through the runtime prelude and player host.
- Support six AdMob formats with App Open, Rewarded Interstitial and programmatic
  Native Advanced cards. Forward activity lifecycle automatically, guard stale
  callbacks and repeated full-screen shows, and clean up overlays on teardown.
  LevelPlay returns `failed`/`unsupported_format` for the three new formats.
- Add typed ad format/lifecycle replies across both ad channels and a Rust/Java
  wire-ID parity contract. Publish pack v18 with six-format ads and scale helpers.

### Fixed (M11.5.1)

- Reserve renderer texture slot 0 for the white texture; runtime atlases and fonts
  begin at slot 1. Refresh player UI theme and font caches on asset changes.
- Convert merged physical system and banner insets to authored canvas units,
  accounting for letterbox margins before reserving UI space.
- Reload banners without a transient hidden event. Use the latest system bottom
  inset for height reporting before layout, log LevelPlay adaptive-size fallback,
  and pause hidden AdMob views. Banner `loaded` events report `height_px: 0`.
- Recognize taps by release distance when no long press fired, including touches
  that move outside slop and return. Avoid replay UI work without input scripts.
- Recover shell repair from corrupt fingerprints while protecting user edits,
  print clean changed-path lists, scope Android scene validation to scene
  directories, and trim diagnostic JSON samples without quadratic serialization.

### Added (M11.5)

- Deterministic scalar/vector springs, camera bounds framing and scene component
  prelude exports. Fixed-capacity tween timelines share scaled motion time and
  report completion tags and saturating overflow counters without hot-loop allocation.
- Flipbook animation state machines with transitions, completion carry and frame
  markers, bounded event delivery, shared rendering capacity and scene lifecycle cleanup.
- Skill pack v17 with YAML frontmatter, motion API guidance and normalized legacy
  pack recognition; Linux ALSA setup instructions for Fedora and Nobara.

### Fixed (M11.5)

- Retain Room, WorkManager and App Startup reflection entry points in AdMob
  minified releases. Keep Android host dependencies out of desktop scaffolds.
- Discover installed NDKs for doctor and CLI builds, expose scaffold icon hints,
  and allow Google sample IDs during explicitly opted-in local debug-signed releases.
- Preallocate motion pool slots on the heap to keep app construction within
  the Windows host stack while retaining allocation-free motion ticks.

### Fixed (M11.4.1)

- Anchored AdMob/LevelPlay banner containers at bottom center with navigation
  inset padding, explicit LevelPlay adaptive sizing and live total-container
  height reports. PlayerHost merges bottom occupancy with system insets by max.
- Vendored the v12 pack fixture so shallow CI clones need no Git history.
- Added consumable storage replies and overflow counts, Pause flushing, single
  payload decoding and per-tick storage service in headless replay commands.
- Closed the Tap/LongPress dead band and removed duplicate LongPress pointer ID;
  surfaced gesture drops in snap diagnostics and routed Back to modals first.
- Separated scene/UI and texture revisions, fixed empty texture slot selection,
  warned on preview slot replacement and excluded effects from frozen overlays.
- Unified UI replay with scene-change rebuilds and recorded safe-area insets;
  removed repeated replay reads, preserved trace tails and named invalid-edit paths.
- Fingerprinted generated Android shell files for safe upgrades and user-edit
  protection; validate every scene before Gradle. Published skill pack v16.

### Changed

- Pause discards gameplay touches; hitstop retains buffered input.
- Particle slot reuse keeps its cursor across expiry, preserving emission history.
- `emit_in_aabb` samples uniformly throughout the bounds.
- `ShapeSdf.z_layer` controls render depth and defaults to zero.
- Android drops letterbox Down touches outside the canvas and clamps active
  Move/Up/Cancel touches to canvas bounds.
- Locked raw schema digest output at 1,712 bytes, below the 2,048-byte ceiling,
  SHA-256 `e43863bbe575ae330c1a1f2b41160b0354af31f35f67d6ac13ee554d154ed2c1`.

### Added and fixed (M11.4)

- Gesture LongPress, flick Swipe classification, pinch cancellation latch,
  zero-allocation overflow counts, UI-aware replay and replay seed/date metadata.
- Bounded bisect hash scanning, scalar-preserving diagnostics and absent-entity
  traces; safe shell repair with `--dry-run`/`--force` and invalid-edit reporting.
- Plugin-aware PlayerHost with one audio installation, persistent host storage,
  haptic queues and Back input. Rust scaffolds use relative engine paths.
- Scene swaps on transition events, additive scene overlays, runtime font/atlas
  loading, injectable Unix time, ShapeSdf depth, captured scrolling, guarded
  toggles, app-owned particles and clamped letterbox input.
- LevelPlay resource values, pinned opt-in UnityAds adapter and UMP fallback;
  pre-Gradle validation, consistent asset prefixes and debug ABI selection.
- Skill pack v15 documents the host seam, runtime APIs and CLI repair workflow;
  v14 packs remain recognized for upgrades. Existing context limits are retained.

### Added (M11.3)

- Fixed-capacity deterministic touch gestures are available through `GameApp`;
  the desktop `mp record` workflow writes replay input accepted directly by
  `mp sim` and `mp check`.
- `mp bisect` locates the first divergent tick with monotone prefix probes;
  `mp trace` emits a bounded entity timeline. Skill pack v14 documents replay,
  gestures and simulation diagnostics.

### Verified locally (2026-12-12, M11.3)

- Locked workspace: **637 passed, 0 failed**; format, locked all-target Clippy,
  release JSON/context/docs contracts (**32/32**, **8/8**, **9/9**), prelude
  compile coverage (**6/6**) and all **8/8** release zero-allocation suites pass.
- The three locked simulation/scaffold hashes remain
  `ed1947465865795a`, `f55156021c8928ca`, and `04f1d8d81584f121`. The raw
  schema is **1,701 B**, SHA-256
  `60a5833a01ebb74a2e169083c822de0a0ac0e1d5e6eebd7612379093f9f3cc12`.
- Skill pack v14 digest is `f2b629d552020a8e`; references measure
  **16,440 B LF / 16,853 B CRLF** and the complete pack **18,372 B LF /
  18,828 B CRLF**. The root instructions remain **973 B LF / 996 B CRLF**.
- Android arm64/API 27 `cargo ndk` and host-crate leak scans pass for both
  Android examples in base and all four optional-feature configurations
  (**10/10** each). Two Android-device gesture tests pass. The fresh base
  release APK is **4,515,330 B**; ELF alignment, `zipalign`, 16-KB and no-SDK
  gates pass.
- The API 36.1 launch gate passes process, gameplay visibility, encrypted
  storage and Back checks, but **does not pass the swipe screenshot assertion**:
  injected touches move the simulation transform while before/after `screencap`
  images remain byte-identical. Treat the presentation/capture mismatch as an
  unresolved release gate; it was not weakened. Disposable AVDs were shut down
  and removed.

### Added (M11.2.1)

- Skill pack v13 adds normalized generated root-agent instructions to the
  seven-file `mp doctor --api-diff` comparison and retains clean v12 upgrade
  recognition.
- `mp doctor [path] --api-diff` resolves nested paths to their project root;
  absent project skill files report actionable asset exit 2.

### Fixed (M11.2.1)

- `mp scene set` resolves entities from raw JSON and can repair invalid scene
  components. Scalar edits splice original byte spans; structural edits touch
  only the smallest changed container and fail closed on ambiguous duplicate
  keys. LF/CRLF formatting, key order and untouched bytes are preserved.
- Cargo lockfile detection now follows the owning workspace only; compiler
  errors take precedence over toolchain heuristics and `cargo fmt` stdout
  appears in failure diagnostics.
- Linux temporary workspace creation is explicit. Android release builds fail
  before Gradle when an old shell lacks generated JNI layout, while the
  `m0_surface` shell now uses isolated Debug/Release generated JNI directories.

### Added (M11.2)

- Agent-loop CLI: `mp check --json` (ordered Rust → validate → sim → snap gate,
  preserving the first failing exit code and reporting `ui_problems: null`
  when snap is skipped), `mp test --json` (compact Cargo/libtest summaries,
  structured diagnostics, literal `--filter`, `--locked` only when a lockfile
  exists), `mp map --json` (zero-scan <2 KB project index with omission
  counts), `mp scene set` and `mp scene patch` (validated surgical edits with
  atomic saves), and read-only `mp doctor --api-diff`.
- Skill pack v12: fixed-width `pack_version`/`api_digest` header in `SKILL.md`
  (digest computed from the LF-normalized placeholder template), covering the
  commands above.

### Fixed (M11.2)

- Frozen ticks buffer live and replay touches (inline 64-slot FIFO, delivered
  once, in order, before fixed stages; `clear_buffered_touches()` discards
  them) and unscaled systems see fresh current-tick input.
  `CameraRig::screen_to_world_unshaken` projects through the clamped camera
  without shake. Desktop collision overlays no longer need a dirty flag.
- CLI and standalone runner share the strict typed `mindpalace.toml` schema.
- Gradle native builds are isolated per variant (`cargoNdkBuildDebug` /
  `cargoNdkBuildRelease`, generated JNI dirs, legacy `src/main/jniLibs`
  excluded, Cargo always invoked); the CLI 16 KB gate and `verify-16kb.ps1`
  inspect the generated variant output and verify the packaged library
  equals its stripped form.
- `snap` seed resolution is flag → manifest `default_seed` → **42** (never 1).
- Documented `RenderPipeline::draw`, `FrameContext`,
  `CameraView::rotation_rad`, `PreviewOptions::initial_window_size` and
  `BuildError` in the v12 Rust reference.

### Verified locally (2026-12-12, M11.2)

- Locked workspace: **618 passed, 0 failed** (470 unit tests in 23 binaries,
  148 integration tests in 33 binaries, 15 empty doc-test blocks). Format and
  locked all-target clippy passed. Serial release CLI JSON contract: **25/25**.
  All **8/8** release allocation binaries pass (10 tests).
- Locked tick-600/seed-42 hashes hold: Star Sweeper replay `ed1947465865795a`,
  no-input snap `f55156021c8928ca`, fresh `2d-arcade` `04f1d8d81584f121`;
  the M4 hybrid snapshot smoke renders non-blank. Schema digest unchanged:
  **1,701 B**, SHA-256 `60a5833a01ebb74a2e169083c822de0a0ac0e1d5e6eebd7612379093f9f3cc12`.
  Skill pack v12: references **16,490 B** on disk (**16,827 B** CRLF-normalized),
  whole pack **18,303 B** on disk (**18,681 B** CRLF).
- Workflow fixtures (output bytes, not tokens): composite verification
  990 B/3 calls → 615 B/1 call; raw Cargo JSON diagnostics 203,921 B →
  `mp test` 298 B (1 call each); onboarding validate+digest+scene read
  8,680 B/3 calls → `mp map` 1,804 B/1 call; surgical edit 2 calls → 1 call
  (324 B vs 291 B read on a minimal scene); upgrade delta doctor+SKILL read
  1,558 B/2 calls → `mp doctor --api-diff` 2,030 B/1 call with no GPU probe.
- Android arm64/API 27 `cargo ndk` checks pass for `m2_arcade` and `mp_player`
  in base and all four feature configurations (10/10), with zero host crates
  (`fdsm`, `image`, `cpal`, `schemars`, `winit`, `clap`, `png`, `notify`,
  `mp_tools`) in the Android trees and no `mp_render_3d` in the base game.
- Fresh base arm64 release APK: **4,513,410 B** — identical size and packaged
  native SHA-256 to the post-Commit-1 baseline (Commits 2–5 add 0 B); all
  four ELF `LOAD` alignments are `0x4000`, and `zipalign -c -P 16 4`, the
  decimal size gate and the no-SDK gate pass. On a clean temporary x86_64
  AVD (created for this run and deleted after), the x86_64 APK passes launch,
  gameplay visibility, swipe, encrypted-storage and Back checks, with the
  JNI bridge installed and no JNI errors; the haptic log line was not
  observed on the emulator (that host path is unchanged since M11.1). The
  attached physical phone keeps its existing install (signature mismatch).

### Verified locally (2026-12-12, M11.2.1)

- Locked workspace: **627 passed, 0 failed** (473 unit tests in 23 binaries,
  154 integration tests in 33 binaries, 15 empty doc-test blocks). Format and
  locked all-target clippy passed on Rust `1.96.0`. Release contracts passed:
  `json_contract` 28/28, `context_budget` 8/8, `docs_contract` 9/9,
  `prelude_skill_pack` 5/5; all **8/8** release zero-allocation suites passed
  (10 tests, zero allocations).
- Scene-set regression changes exactly one line while preserving all untouched
  bytes and LF/CRLF endings in `m2_arcade` scene copies.
- Skill pack v13: references **16,405 B LF / 16,827 B CRLF**; whole pack
  **18,263 B LF / 18,727 B CRLF**. `SKILL.md` is **885 B** and root agent
  template is **973 B**.
- Locked determinism hashes hold: Star Sweeper replay `ed1947465865795a`,
  no-input snapshot `f55156021c8928ca`, fresh `2d-arcade` scaffold
  `04f1d8d81584f121`. `mp schema digest` remains **1,701 B** with SHA-256
  `60a5833a01ebb74a2e169083c822de0a0ac0e1d5e6eebd7612379093f9f3cc12`.
- Five `m0_surface` Gradle task combinations pass dry-run parity. Android API
  27 `cargo ndk` check passes with zero host-only or `mp_render_3d` leakage in
  the base tree. Fresh base `m2_arcade` arm64 APK: **4,513,410 B**; `4/4` ELF
  `LOAD` segments at `0x4000`, packaged native hash, zipalign, 5,000,000 B
  ceiling and no-SDK checks pass.
- The x86_64 release APK passes launch, visible gameplay, swipe, encrypted
  storage and Back checks on a disposable API 36.1 AVD. The existing AVD's
  differently signed installation is left untouched; the release haptic trace
  is not required because minification removes it.

### Added (M11.1)

- Runtime-only `CameraRig` with follow smoothing, deadzone, bounds, zoom,
  logical-canvas projection and deterministic trauma shake. UI stays in screen
  space; camera randomness is independent of gameplay. Reload preserves rig
  configuration and restarts transient shake from the construction seed.
- Tick-latched hitstop and time scale, unscaled callbacks, live `Parent`
  transform hierarchies capped at 16 links, and inline `EntityPool` registrations.
  Collision, camera follow, text, sprites, flipbooks and emitter origins use world
  transforms; snapshots retain authored local transforms and parent links.

### Fixed (M11.1)

- `sim` and `snap` resolve seed from the explicit flag, owning manifest, then 42.
  Preview reads logical window dimensions independently of canvas and snapshot
  size. A nearer Cargo project boundary stops manifest inheritance.
- Later 3D passes preserve earlier 2D pixels. Layered UI uses separate instance
  buffer ranges, including clipped scroll passes. Duplicate cameras fail before
  reload mutation. Mixed Gradle Debug/Release tasks require explicit `mpRelease`.
- Recorded engine selection is announced once on stderr when it selects a
  different checkout. Alignment gate size messages use decimal bytes.

### Verified locally (2026-12-12, M11.1)

- Locked workspace: **598 passed, 0 failed** (463 unit tests in 23 binaries,
  135 integration tests in 32 binaries, 15 empty doc-test blocks). Format and
  all-target clippy passed. New Rust modules and tests remain below 300 lines.
- Camera projection, rotated bounds, shake independence/reseed, UI clipping
  and disjoint uploads, hierarchy reload atomicity, tick latching and deferred
  bursts pass. The combined camera/hierarchy/time/pool loop allocates nothing.
- Android arm64/API 27 checks and dependency trees pass for both player and
  Star Sweeper in base and all four feature configurations. Gradle rejects
  ambiguous mixed variants and accepts both explicit native profiles in all
  three shells.
- The x86_64 API 36.1 AVD passes 16 CPU tests across camera, game feel,
  hierarchy/pooling, runtime allocation and portable scalar rotation suites.
- Schema digest: **1,701 B / 2,048 B**. Rust reference: **4,091 B / 4,800 B**;
  reference total: **16,407 B / <17,000 B**; pack: **18,107 B / 19,000 B**.
  The dependency lock retains all versions, including libm 0.2.16 and
  lock_api 0.4.14.
- All **8/8** release allocation binaries pass (10 tests); the release CLI JSON
  contract passes **20/20** with one test thread after an intermittent concurrent
  snapshot-process failure. All three tick-600/seed-42 hashes remain locked:
  `ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`. M4 snapshot passes.
- Fresh base arm64 release APK: **4,511,490 B** (4.30 MiB), with the explicit
  local debug-signing opt-in. All four ELF `LOAD` alignments are `0x4000`;
  `zipalign -c -P 16 4`, decimal size and no-SDK gates pass.
- Fresh x86_64 API 36.1 AVD: launch, resumed activity, visible gameplay, swipe,
  encrypted-storage round trip and Back pass with no fatal logcat signatures.
  Both task-started AVDs were shut down with `adb emu kill`; the temporary AVD
  was deleted. The existing installation was preserved after a signing mismatch.

### Fixed (M10.8)

- Rendering converts authored sRGB at the GPU boundary. A 2D-only pipeline
  list clears before drawing; a leading 3D pass can own the clear. Image
  tint, particle colours and scene backgrounds now agree with shape fills.
- UI labels keep 96 UTF-8 bytes without splitting a character. Snapshot
  diagnostics report nonzero label truncations and widget/event drops. The
  collision regression exercises a rejected layer/mask pair alongside a hit.
- Billing decodes in-app and subscription restores as purchase lists and can
  report their source, even when empty. `UiCommand::Purchase` now takes a
  `product_type` and `sku`; use `BillingProductType::InApp` or `Subs`.
- Android delivers Destroy before leaving the loop, dispatches consent on the
  UI thread, and reports actual Play Games intent outcomes. Invalid storage
  keys return `bad_payload`; an AAudio stop timeout is logged before close.
- The CLI reads Cargo targets from TOML and rejects unknown project settings.
  Rust scaffolds use the selected engine checkout for dependencies and linker
  config. A missing explicit preview shader is reported without creating it.
- Android shells infer the native profile for direct Debug tasks and accept
  `[android].locales` (English by default, `[]` for all). Star Sweeper includes
  nested scene JSON; the 3D example reports unsupported optional features.
- Skill pack v11 corrects storage, host imports, input timestamps, billing and
  release signing. Packaging checks clean up temporary extracted libraries;
  the launch gate restores device settings. Public-doc tests now cover Markdown
  reference definitions and verify release-tag URLs offline.

### Verified locally (2026-12-12, M10.8)

- Locked workspace: **576 passed, 0 failed** (461 unit tests in 23 binaries,
  115 integration tests in 25 binaries, 15 doc-test blocks with 0 doc tests).
  Format and locked all-target clippy passed, with zero manifest or Rust warnings.
- Mid-grey clear and ShapeSdf centre both read RGBA `(128, 128, 128, 255)`;
  the black control read `(0, 0, 0, 255)` outside the shape.
- All **8/8** locked release allocation suites passed. The UI emitted a
  resolved Image sprite on each of 120 measured frames with zero heap allocations.
  The release CLI JSON contract passed all 18 tests.
- At tick 600, seed 42, Star Sweeper retained `ed1947465865795a` with replay
  input and `f55156021c8928ca` for a no-input snapshot. A fresh `2d-arcade`
  scaffold retained `04f1d8d81584f121`.
- Android arm64/API 27 base and all four optional feature checks passed.
  Gradle compiled `PlayGamesAdapter` and `EngineShim` with `play-games` enabled.
- The fresh base arm64 APK measured **4,495,618 B** (4.29 MiB), using the
  explicit local debug-signing opt-in. `size_gate.passed` and `16kb.passed`
  were true. All four ELF `LOAD` segments aligned at `0x4000`;
  `zipalign -c -P 16 4` and the `-Expect none` SDK check passed.
- The fresh x86_64 APK passed launch, swipe, encrypted-storage and Back checks
  on an API 36.1 AVD. The gate restored both Android dialog settings after
  success and after a deliberately failed launch.

### Fixed (M10.7)

- Billing results carry numeric `responseCode` separately from diagnostic
  `detail`; consume results omit purchase tokens from diagnostic text. Missing
  wire codes decode as BillingClient `ERROR` (`6`).
- AdMob and LevelPlay defer SDK initialization until the first load so games
  can obtain consent first. LevelPlay queues loads until asynchronous init
  succeeds and cancels a pending banner on destroy; banner attachment is guarded.
- Android and desktop queue widget input in `GameApp`. Fixed systems can read
  the events, which survive render-only frames and clear at the end of one tick.
  Closed modals retain their identity for reopening while skipping render and
  hit-test subtrees. Scrolled hits use visible rectangles and ancestor clips.
- UI validation rejects invalid dimensions, padding, slider ranges and scroll
  limits. Slider taps emit a change on press, and scroll inertia scales and
  damps with elapsed time while guarding negative ranges.
- Compiled-game runners reject duplicate value flags with exit `1`. Font-bake
  JSON reads named metadata and RGBA paths from `BakeReport`; the output list
  remains available. Save docs distinguish RAM-only `MemoryStorage` from
  Android encrypted persistence through `EngineShim::storage_save`.

### Verified locally (2026-12-12, M10.7)

- Windows PowerShell 5.1: format and locked workspace clippy passed with
  zero warnings, including manifest warnings. `cargo test --workspace --locked`
  reported **565 passed, 0 failed**: 456 unit tests in 23 binaries,
  109 integration tests in 24 binaries, and 15 doc-test blocks (0 doc tests).
  Includes `context_budget`, `prelude_skill_pack`, `docs_contract` and the
  fixed-tick widget-event integration regression.
- AdMob, LevelPlay and Billing Java adapters compiled against their configured
  SDKs in separate AdMob/Billing and LevelPlay/Billing debug compile runs.
  Android arm64 base checks and each monetization/billing feature passed with
  NDK 28.2.13676358 at API 27.
- All **8/8** locked `--release` allocation suites passed at 0 heap allocations.
  The replay/snapshot state hashes remain `ed1947465865795a`,
  `f55156021c8928ca` and `04f1d8d81584f121`.
- The freshly built base arm64 release APK measured **4,493,954 B** with
  `size_gate.passed` and `16kb.passed` true, four ELF `LOAD` segments at
  `0x4000`, clean ZIP alignment and no optional SDK markers. The artifact used
  the explicit local debug-signing opt-in.
- The fresh x86_64 base APK passed the API 36.1 AVD launch gate: gameplay,
  swipe input, encrypted-storage round-trip and Back handling. The temporary
  verification AVD was removed afterward.

### Fixed (M10.6)

- Billing reports a non-OK `launchBillingFlow` result immediately as
  `purchase_error`. Disconnected purchase taps return `billing_disconnected_retry`
  instead of opening a stale purchase sheet after reconnect. The reconnect
  queue holds at most 32 non-purchase commands and reports overflow.
- Compiled-game runners reject unknown or misplaced flags with exit `1`
  and create missing parent directories for state dumps and snapshots.
- Desktop collision overlays cache empty results and rebuild after scene
  reload without cloning the scene each frame. Atlas frame validation rejects
  coordinate overflow, and UI diagnostics warn about dropped widget events.

### Added (M10.6)

- `mp bake font --json` reports output paths, atlas dimensions, glyph counts
  and missing glyphs. `--verbose` lifts the JSON budget; errors use the
  standard single-object envelope.
- A CLI build waiting on another build's output lock prints one stderr notice.
  The CLI reference now distinguishes missing scene files and IO errors
  (exit `2`) from missing referenced atlases/fonts (validation exit `1`).

### Verified locally (2026-12-12, M10.6)

- Windows PowerShell 5.1: format and locked workspace clippy passed with
  zero warnings, including manifest warnings. `cargo test --workspace --locked`
  reported **554 passed, 0 failed**: 446 unit tests in 23 binaries,
  108 integration tests in 23 binaries, and 15 doc-test blocks (0 doc tests).
  Includes `context_budget`, `docs_contract`, font JSON, runner flags and IO,
  atlas overflow and widget-event overflow regressions.
- The billing adapter compiled against Play Billing 9.1.0. Base Android
  arm64 checks passed with NDK 28.2.13676358 at API 27. All three locked
  replay/snapshot hashes remained unchanged. Build-lock contention produced
  one stderr notice, waited for release, and preserved pure JSON stdout.

### Fixed (M10.5)

- WAV decoding rejects clips longer than 30 seconds before allocating the
  resampled samples. Longer music tracks can use Ogg Vorbis streaming.
- Android and desktop hosts recover a lost GPU device by rebuilding the surface
  and device-owned renderers. Surface setup falls back to the first supported
  present mode when FIFO is unavailable, and 2D draws skip missing atlas slots.
- Single-line MSDF ellipsis works beyond 512 glyphs, nonpositive `min_scale`
  uses the documented 0.5 floor, and all 64 widget slots can hold scroll containers.
- Gradle release builds require signing or an explicit local debug-signing
  opt-in, plus non-sample credentials for enabled SDKs that need them.
  `mp build android` clears old outputs for the requested variant and reports
  a missing Gradle shell as `toolchain`. Release DEX keeps Java warnings and errors.

### Verified locally (2026-12-12, M10.5)

- Windows PowerShell 5.1: format and locked workspace clippy passed with
  no warnings. `cargo test --workspace --locked`: **547 passed, 0 failed**
  — 441 unit tests in 23 binaries, 106 integration tests in 23 binaries,
  and 15 doc-test blocks (0 doc tests). Includes `context_budget` and `docs_contract`.
- All **8/8** locked `--release` allocation suites passed at 0 heap bytes.
- The locked replay and snapshot state hashes are `ed1947465865795a`,
  `f55156021c8928ca` and `04f1d8d81584f121`. The GPU loss path compiles for
  desktop and Android arm64; NDK checks passed for the base crates and each
  service feature individually.
- The base `m2_arcade` arm64 release APK measured **4,491,522 B**. It passed
  the size, ELF alignment, ZIP alignment and no-SDK checks. Disassembly
  confirmed both `Log.w` and `Log.e` calls in release DEX.

### Fixed (M10.4)

- **Base APK size gate.** A requested base release APK fails with exit `4`
  and `error_class: "size_gate"` if Gradle produces no `arm64-v8a` split. The
  strict size ceiling still applies when the split exists; bundle-only and
  feature builds do not require it.
- **Windows signing check.** The workflow logs the JSON and Cargo exit
  code before asserting `ok: false`, `exit_code: 4`, `error_class: "signing"`
  and `release_signing: "debug-fallback"`. After the assertions it exits the
  step with `0`; previously the Actions PowerShell wrapper propagated the
  expected Cargo exit `4` and failed the step.
- **Linux ICD probe.** Listing software Vulkan drivers is diagnostic only
  and cannot stop the workspace tests if the ICD filename or directory moves.

### Changed (M10.4)

- CI uses Ubuntu 24.04 and Windows with SHA-pinned actions and Rust 1.100.1,
  retains clippy on the Rust 1.96.0 MSRV, locks dependency resolution, and
  sets job timeouts and cancellation for superseded runs. The Linux quality
  job runs the docs contract and checks the AdMob/LevelPlay exclusivity guard.
- Android CI cross-checks the core crates and each service feature separately
  with NDK 28.2.13676358 for `arm64-v8a` at API 27. Packaging and device
  scripts remain Windows-only local or release gates.

### Verified locally (2026-12-11, M10.4)

- On Windows, format and clippy passed with Rust 1.96.0 and 1.100.1;
  `cargo test --workspace --locked` reported **541 passed, 0 failed** across
  46 test binaries and 15 doc-test blocks (0 doc tests executed) on both.
- The signing step passed in Windows PowerShell 5.1 and PowerShell 7. The
  AdMob/LevelPlay combination failed with the expected compiler diagnostic;
  NDK checks passed for the base crates and each of the four service features.

M10.3 scaffold/runtime seam fixes and CI adjustments: `mp new` emits a buildable
Android shell with recursive asset globs, and the runtime honours atlas trim,
colour/alpha tweens and scene transitions.

### Fixed (M10.3)

- **Linux CLI tests.** The GPU-less Ubuntu runner had no Vulkan ICD, so the
  headless `mp bench` / `mp snap` adapter request failed and exited `4`. The
  workflow installs `mesa-vulkan-drivers` (Lavapipe) next to `libasound2-dev`
  and `pkg-config` and reports the ICD it found.
- **Windows release-signing gate.** The check clears `MP_KEYSTORE_PATH`,
  `MP_KEYSTORE_PASSWORD`, `MP_KEY_ALIAS` and `MP_KEY_PASSWORD` so it exercises
  the missing-key path. It asserts exit `4` with `error_class: "signing"` and
  `release_signing: "debug-fallback"`.
- **MSRV job.** It installs `components: clippy, rustfmt` and runs clippy with
  `-D warnings`, so the `rust-version = "1.96"` claim covers lints, not just
  compilation.
- **`mp new` Android shell.** The Gradle `cargoNdkBuild` task forwards
  `--features`; the `mpRepoRoot` probe checks `[workspace]` instead of a bare
  `Cargo.toml`, so a `--template rust` project roots itself; and every scaffold
  now ships `android/gradle.properties` (with `android.useAndroidX`), which
  AGP read as missing on a fresh clone.
- **Template asset globs.** Android packaging uses `**/*.json` recursively and
  excludes `**/*.png`, `**/*.ttf`, `**/*.otf` and `**/*.frames.json`, so nested
  scenes reach the APK without pulling in host-only bake artifacts.
- **16 KB alignment check.** `elf_align` accepts `a >= 0x4000 && a % 0x4000 ==
  0`, matching the linker's power-of-two multiple rule; `scripts/verify-16kb.ps1`
  and the `build.rs` message were updated with it.
- **JNI back press and audio focus.** Critical signals are drained before the
  event ring, so a latched `BackPress` or audio-focus loss is not delayed behind
  up to 256 queued events (a dropped loss keeps audio playing over a phone
  call).
- **Android player host.** A packaged scene that fails to load now logs the
  error and draws a built-in asset-free fallback instead of panicking, which
  under `panic = "abort"` killed the process with no on-screen trace.
- **Atlas trim.** A trimmed atlas frame keeps its trimmed quad size and shifts
  to where the untrimmed sprite would have drawn those pixels
  (`frame_placement`), so sprites are no longer squashed back to
  `source_w × source_h`. Nine-slice panels stay on `frame.w`/`frame.h`.
- **Colour and alpha tweens.** Both properties were authored but never applied.
  `Color` writes all four channels, `Alpha` drives only channel 3 (clamped
  `0..=1`) so a fade never clobbers an authored tint, and `ShapeSdf` updates its
  fill and border.
- **Scene transitions.** A declarative scene-load transition runs
  `begin_enter()` (fade in, no `Swapped`) and `GameApp::take_transition_event()`
  reports `Swapped`/`Finished` exactly once so a host can swap scenes.
- **Texture slots across hot reload.** Surviving atlases and fonts keep their
  previous slot ids before new ones are allocated, so adding an alphabetically
  earlier atlas no longer rebinds an existing texture to the wrong pixels.
- **Audio after a stream reopen.** `AudioHandle::resume()` stores the rate the
  reopened Android stream selected, keeping `sample_rate()` in step with the
  mixer clock.
- **3D camera inputs.** `look_at` returns the identity for `eye == target` and
  picks a fallback axis when `up` is parallel to the view direction;
  `perspective` clamps non-finite or degenerate field of view, aspect and depth
  range. A `NaN` there used to cull the whole scene with no error.
- **Reserved entity ids.** `u64::MAX` is rejected with `ID_RESERVED` (it is the
  allocator's sentinel) and `MpWorld::reserve_through` saturates instead of
  wrapping back to `0`.
- **Shadow and collider validation.** `shadow_feather` must be `0..=256`,
  `shadow_strength` `0..=1` and `shadow_offset` within `±4096` (`INVALID_SHADOW`);
  collider errors name the enum path actually used in JSON
  (`shape.Circle.radius`, `shape.Aabb.half_extents[1]`).
- **Bounded casts and arithmetic.** UI hit-testing converts node indices with
  `u16::try_from`, nine-slice insets clamp each opposite pair to their frame
  (so the middle band cannot go negative), atlas packing indexes pixels in
  `usize`, and the collision grid subtracts from `MAX_CELL_ENTRIES` with
  `saturating_sub`. Registering a component name twice now logs a warning in
  every profile instead of `eprintln!` in debug only.

### Changed (M10.3)

- **Docs drift.** `mp sim --expect-state` and the `--aab`-only size-gate
  behaviour are documented, `--verbose` lists every budgeted command (including
  `new` and `bench`), and the scaffold `AGENTS.md` size matches the shipped
  22-line template.

### Verified (2026-12-11, M10.3)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean, 0 warnings; `cargo test --workspace`: **538 passed,
  0 failed** across 46 test binaries + 15 doc-test blocks (61 test targets,
  0 doc tests executed).
- **8/8** `--release` zero-allocation suites at 0 heap bytes
  (`mp_audio/{zero_allocation,zero_allocation_stream}`, `mp_render_2d`,
  `mp_render_3d`, `mp_runtime/{zero_allocation,zero_allocation_collision,
  zero_allocation_ui}`, `m2_arcade`).
- Locked hashes hold: `mp sim` 600/42/`test-input.json` `ed1947465865795a`,
  `mp snap` 600/42 `f55156021c8928ca`, fresh `2d-arcade` scaffold 600/42
  `04f1d8d81584f121`.
- `cargo ndk -t arm64-v8a check -P 27 -p m0_surface -p mp_android -p mp_audio
  -p mp_player_host -p m2_arcade`: green, 0 host crates in the Android tree.
- The release-signing command returned exit `4` with
  `{"ok":false,"error_class":"signing"}` in local Windows verification.

M10.1 production hardening: asset references are contained to the project,
release builds fail closed without a release key, `--json` is exactly one
object on every exit code, and Play Billing survives a Play Store update.

M10: deterministic atlas-directory baking with trim/extrude packing and a
fixed-capacity 2D collision world with allocation-free queries (on top of M9
agent-first CLI reports, latency-aware OGG audio, sub-frame input timestamps
and versioned saves).

M9: agent-first CLI reports, latency-aware audio with OGG streaming, sub-frame
input timestamps and tactile haptics, capsule/line primitives, UI images and
versioned saves (on top of M8 ads/billing and M6 consent/snapshots).

M10.2 CI and seam-bug polish: the quality, determinism and MSRV gates run on
Linux and Windows, hot reload keeps the construction seed, and Star Sweeper's
bomb and touch seams no longer drift.

### Added (M10.2)

- **Linux and MSRV CI.** The quality and locked-determinism matrices run on
  `ubuntu-latest` (installing `libasound2-dev` and `pkg-config`) and
  `windows-latest`, and a dedicated `dtolnay/rust-toolchain@1.96.0` job runs
  `cargo check --workspace --all-targets`, so the `rust-version = "1.96"` claim
  is enforced. `cargo-ndk` installs through `taiki-e/install-action@v2`.
- **Scheduled-drop visibility.** `MixState` counts `PlayAt` requests rejected
  by a full pending table in an `AtomicU64`; `AudioHandle::dropped_scheduled()`
  exposes it without locking or allocating.

### Changed (M10.2)

- **Bomb blast radius.** Star Sweeper's pulse now deactivates only asteroids
  within `PULSE_RADIUS` of the ship instead of the whole field, so the locked
  600/42/`test-input.json` `state_hash` moves to `ed1947465865795a` (still 174
  entities). The `mp snap` snapshot hash `f55156021c8928ca` is unchanged
  because it runs no input script.
- **Test totals.** `cargo test --workspace` is **516 passed, 0 failed** across
  45 test binaries + 15 doc-test blocks (60 test targets).
- **Docs drift.** `fx.step()` is documented as running after `PostUpdate`,
  `Snapshot`/`SnapshotEntity` are described as an inspection/`mp diff` format
  rather than automatic `GameApp` replay, `clear_first` explains which pass
  owns the clear, the zero-allocation section counts eight suites, and the
  stale dev-only `verify-m3.ps1` reference is gone from the Android guide
  (which is published in the mirror).

### Fixed (M10.2)

- **Hot-reload determinism.** `GameApp` keeps its construction `seed`, so a
  reloaded scene rebuilds `FxState` with the same RNG sequence as a clean run;
  `run_fixed_systems` borrows the stage slice instead of panicking on an index.
- **Modal backdrop taps.** Layer-0 hit targets are pruned while a modal is
  open and modal children inherit its layer, so a tap outside the panel cannot
  click the button behind it while the panel's own controls still work.
- **Preview watcher root.** The scene directory is captured from
  `scene_path.parent()` before the parent set is built, so a failed watch on
  `scenes/` returns an error even when `assets/` sorts first.
- **Android/audio seams.** The deprecated `fetch_update` calls are replaced
  with `compare_exchange_weak`, poisoned `BRIDGE` locks recover instead of
  aborting under `panic = "abort"`, a device-reported `0` Hz sample rate falls
  back to 48 kHz, and a full voice pool steals the most advanced non-looping
  voice.
- **Stuck touch pointers.** Star Sweeper clears `drag_pointer`/`tap_pointer` on
  `TouchPhase::Cancel` and on pause/focus-loss lifecycle events, so a lost `Up`
  cannot wedge the ship into bomb-only mode.

### Added (M10.1)

- **Asset containment.** `resolve_within` returns a root-relative path and
  rejects absolute references, `..` above the project root and symlinks that
  escape it; `FsAssetSource` refuses absolute/`..` reads; `mp validate` reports
  `ASSET_OUTSIDE_PROJECT` instead of opening the file. `GameApp`, versioned
  stores and the host tools anchor on an absolute `project_root(scene_path)`.
- **Release signing gate.** A release APK/AAB with no release key stops before
  Gradle with exit `4` and `error_class: "signing"`. `--allow-debug-signing` is
  the explicit opt-in for a local size / 16 KB check.
- **Per-build Gradle logs.** Each build owns an exclusive log directory, so a
  second build never appends to the first; `--json` failures carry a plain-text
  excerpt of at most 20 root-cause lines (ANSI colour and `\r` rewrites
  stripped).
- **Required SDK ids.** `android.admob_app_id`, `android.levelplay_app_key` and
  `android.play_games_app_id` are validated per feature and forwarded as `-P`
  properties instead of silently falling back to Google's sample ids.
- **CI, security policy and docs contract.** A GitHub Actions workflow runs
  `rustfmt`, `clippy -D warnings`, the workspace tests, both locked determinism
  hashes, the fail-closed signing assertion and installs `cargo-ndk`;
  `SECURITY.md` documents private disclosure; a docs contract test keeps every
  public link, wiki page and sidebar entry resolvable.
- **Save version peeks.** `VersionedSave::peek_version_json` /
  `peek_version_bytes` and `from_{json,bytes}_expecting` let a loader report the
  stored version and reject a mismatch without decoding into the wrong type.
- **Safe ECS helpers.** `MpWorld::{insert, get, remove, has, reserve_through}`
  resolve a `StableId` first and return `ComponentError` for a stale id.
- **Host-testable Android focus.** `mp_android::focus` latches Back and the
  audio-focus classes in one atomic bitset and drains them on the game thread.

### Changed (M10.1)

- `--json` stdout is exactly one object for every exit code `0`-`4`; a command
  that already printed its own report marks the error so `main` never emits a
  second envelope, and a forwarded `cargo run` child that exits outside `0..=4`
  (including `101` or a signal) is folded into `4`.
- `android.min_sdk` must be at least `27` and `target_sdk` at least `min_sdk`;
  the same `min_sdk` is passed to `cargo-ndk` as `-PmpNdkPlatform`, so the
  manifest floor and the native build target cannot drift.
- The agent skill pack grew with the Billing reconnect and acknowledgement
  rules; its single-file, total-reference and whole-pack byte ceilings were
  re-baselined with headroom.
- Crate manifests inherit `repository` and `homepage` from the workspace.

### Fixed (M10.1)

- **Billing reconnect.** Play Billing is a bound service, and after a Play Store
  update every call failed for the rest of the session. The adapter now retries
  with backoff (0.5 s doubling to 30 s), queues commands issued while it is
  down and replays them after re-reading owned purchases.
- **Audio focus race.** A queued Loss could override a later Gain and leave the
  game muted; the latch is last-write-wins and Gain is drained on resume.
- **`next_range` inverted bounds.** A reversed range is swapped instead of
  panicking, and the span is computed in `i64` so full `i32` ranges cannot
  overflow.
- **OGG decode.** Growth is one pass with no per-packet churn, and both the
  decoder and the stream path stop at the 30 s (`1,440,000` frame) clip cap
  with a clean `TooLong` error.
- **Release DEX logging.** ProGuard declarations drop `android.util.Log` calls
  and their string constants from release builds in the template and all three
  example shells.

### Added (M10)

- **Atlas directory bake.** `mp bake atlas <dir>` packs every PNG under a
  directory into one sheet: transparent borders are trimmed, edge texels are
  extruded so bilinear filtering cannot bleed neighbours, and the packer is
  deterministic (MaxRects BSSF, `h DESC, w DESC, name ASC`; candidate bins grow
  in power-of-two steps from `ceil(sqrt(area))` to `--max-size`, alternating
  width and height). Flags: `--padding <px=2>`, `--extrude <px=1>`,
  `--max-size <px=2048>`, `--pot`, `--no-trim`, `--json`, `--verbose`.
- **Trim metadata.** `AtlasFrame` gains optional `source_w`/`source_h`/`trim_x`/
  `trim_y` (skipped when absent, so existing atlases stay byte-identical) plus
  `AtlasFrame::new(x, y, w, h)`. A frame rect holds the inner trimmed sprite
  and `occupancy` counts trimmed area over the sheet area.
- **Bounded bake errors.** A sprite that cannot fit exits `1` through
  `print_json_with`: `{"ok": false, "exit_code": 1, "error": "sprite 'icon'
  (438x438) does not fit in --max-size 64"}`; the failure maps to
  `CliError::validation`, not `asset`.
- **Collision world.** `mp_runtime::collision::CollisionWorld` is a
  fixed-capacity, direct-indexed hash grid (`GRID_TABLE_SIZE`,
  `MAX_CELL_ENTRIES`, `MAX_OVERFLOW`) with `Box<[T]>` buffers built once in
  `new()`, a stack bitset for dedup, and `rebuild`, `query_point`, `query_aabb`,
  `query_circle`, `overlap_pairs` and `raycast`. `overlap_pairs` covers
  grid-vs-overflow, overflow-vs-grid and overflow-vs-overflow and reports `mtv`
  as the push applied to `a` (the lower `StableId`); the DDA `raycast` tests
  every overflow entry too. `Send + Sync`, no allocation after warmup.
- **Ray helpers.** `mp_core::ray2d::{Ray2d, RayHit2d, raycast_aabb,
  raycast_circle}`: slab AABB and quadratic circle casts, `Ray2d::unit_dir()`
  for normalization, and `t`/`max_distance` in world-distance units.
- **Schema.** `mp_schema::collision::{Collider2d, ColliderShape2d}`
  (`Aabb { half_extents }` / `Circle { radius }`) with `offset`, `layer`, `mask`
  and `is_trigger`; the validator rejects non-positive extents/radius and an
  empty layer. It is not a snapshot built-in, so the locked hashes stay inert.
- **Prelude and skill pack v10.** The runtime prelude re-exports the collision
  types, `SKILL_PACK_VERSION` is `10` (references 14,438 B / 14,500, pack
  16,200 B / 16,384) and the pack is digest-checked.
- **Eighth hot-loop suite** `mp_runtime/zero_allocation_collision`: 500
  warmed cycles over 256 colliders (one oversize box forcing the overflow path)
  running `rebuild`, point/AABB/circle queries, `overlap_pairs` and `raycast`
  at 0 heap bytes.

### Changed (M10)

- `crates/mp_cli/src/runner.rs` factory tests moved to `runner_tests.rs`, so
  the runner file shrinks instead of growing past the review threshold.

### Fixed (M10)

- A UI `Image` with no `atlas` now scans every loaded atlas in `BTreeMap` order
  instead of giving up on the first miss, so a sprite defined in a later atlas
  resolves.
- Scene asset containment now anchors on the asset source's namespace instead
  of the host working directory (`mp_platform::assets::anchor_scene`). The
  packaged Android app aborted at startup because its scene path was
  absolutized against the device cwd, so `project_root` became `<cwd>/scenes`
  and every `../assets/...` reference was rejected as escaping. A source with
  no filesystem root (`AndroidAssetSource`, in-memory test assets) now keeps
  namespace-relative scene paths, while filesystem sources stay absolute.
- `mp build android` no longer packages a stale `.so` when a debug build is
  followed by a release build. `cargo-ndk` copies a library only for a crate it
  actually compiled, so a cached release left the debug `.so` in
  `app/src/main/jniLibs`; the release size gate caught it (19,437,442 B) but the
  16 KB check had already validated that stale library. The Gradle `cargoNdkBuild`
  task now clears `jniLibs` before it runs, in the CLI template and in the
  `m0_surface`, `m2_arcade` and `m4_hybrid_3d` shells.

### Verified (2026-12-11, M10)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean, 0 warnings; `cargo test --workspace`: **509 passed,
  0 failed** across 45 test binaries + 15 doc-test blocks (60 test targets,
  0 doc tests executed).
- **8/8** `--release` zero-allocation suites at 0 heap bytes
  (`mp_audio/{zero_allocation,zero_allocation_stream}`, `mp_render_2d`,
  `mp_render_3d`, `mp_runtime/{zero_allocation,zero_allocation_collision,
  zero_allocation_ui}`, `m2_arcade`).
- Locked hashes hold: `mp sim` 600/42/test-input `1781c3e031c5840f`, `mp snap`
  600/42 `f55156021c8928ca`, fresh `2d-arcade` probe 600/42
  `04f1d8d81584f121`.
- `cargo ndk -t arm64-v8a check -p m0_surface -p mp_android -p mp_audio`:
  green. Android `cargo tree --target aarch64-linux-android` clean (no host
  crates) for `mp_player`, `m2_arcade` and `m4_hybrid_3d`.
- Live bake on launcher PNGs: directory bake 3 frames 1024×1024, occupancy
  `0.4207`, `trimmed 1`, padding 2; `--pot` also 1024×1024; `--max-size 64`
  exits 1 with the JSON envelope; a single PNG reports `frame_count 1`; `--verbose`
  lists frames with `source_w`.
- Release artifacts (16 KB PASS, feature-gating `-Expect none` PASS for APK and
  AAB, `verify-release-artifacts` PASS, no `tone.ogg`): `m2_arcade` APK
  **4,496,898 B** / AAB 8,789,470 / symbols 3,915,331; `m4_hybrid_3d` APK
  **4,032,746 B** / AAB 7,791,555 / symbols 3,406,722; fresh `rust` template
  **4,425,398 B** / AAB 8,720,689 / symbols 3,886,851. All base APKs are under
  5,000,000 B.
- On-device gate on the API 36.1 AVD with the x86_64 split
  (`-ExpectBridge -TestBack -StorageProbe -MinShipShift 0`):
  **`RESULT: PASS`**, including the JNI bridge, haptic dispatch and encrypted
  storage round-trip. The AVD repaints a frozen frame, so the swipe centroid
  assert measures `0.0` px shift; that environment behaviour was already
  documented in M7 (a pre-M7 bisect build reproduces it), hence the explicit
  `-MinShipShift 0`.

### Verified (2026-12-11, M9.6)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test --workspace`: **404 passed, 0 failed**
  across 35 test binaries + 15 doc-test blocks (50 test targets).
- `cargo ndk -t arm64-v8a check -p m0_surface -p mp_android -p mp_audio`:
  green, so the target-gated dependencies still reach the Android build of
  `m0_surface`.

### Fixed (2026-12-11, M9.6)

- **`m0_surface` host dependencies are target-gated.** `mp_core`,
  `mp_platform`, `mp_render` and `log` join `mp_android` under
  `[target.'cfg(target_os = "android")'.dependencies]`, so the host build has
  an empty `[dependencies]` table and no unused dependencies.
- **Workspace scene-subdir dispatch is covered.** A new `compiled_runner` test
  passes a scene at `scenes/x.scene.json` in a `rust`-template workspace
  (`members = ["core", "host"]`) and asserts it resolves the `host` package.
  Doc comments now state that `workspace_members` matches literal paths (no
  globs) and that `is_engine_checkout` detects the engine root by
  `crates/mp_player/Cargo.toml`.
- **Docs.** `docs/CLI_REFERENCE.md` notes that a scene with no manifest of its
  own inside the engine checkout, or a data-only project, renders locally
  instead of dispatching, and
  the unmeasured "no Cargo manifest warnings" claim is gone from the M9.4 and
  M9.5 entries (the host dependencies were target-gated here, in M9.6).

### Verified (2026-12-11, M9.5)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test
  --workspace`: **403 passed, 0 failed** across 35 test binaries + 15 doc-test
  blocks (50 test targets).
- `cargo ndk -t arm64-v8a check -p m0_surface -p mp_android -p mp_audio`:
  green, so the target-gated `mp_android` dependency still reaches the Android
  build of `m0_surface`.
- `mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600 --seed
  42 --json`: 174 entities, `state_hash f55156021c8928ca`.

### Fixed (2026-12-11, M9.5)

- **`mp new --template rust` dispatch restored.** `compiled_runner` now stops
  at the nearest project boundary: a directory with `mindpalace.toml` and no
  `Cargo.toml` is data-only and never borrows a parent workspace, and a
  manifest is always the last step of the upward walk. `[workspace] members`
  are scanned only for a project workspace, never for the MindPalace engine
  checkout (recognised by `crates/mp_player/Cargo.toml`), so a scene with no
  manifest of its own cannot dispatch to `examples/m2_arcade`.
- **`m0_surface` target-gates `mp_android`.** The dependency moved under
  `[target.'cfg(target_os = "android")'.dependencies]`, so a host build no
  longer reports it as unused while the Android build is unchanged.
- **Docs.** The M9.2 clippy claim is replaced by the measured facts, test
  counts name the 35 test binaries and 15 doc-test blocks, and the clippy row
  covers MSRV `1.96` and current stable (`1.100+`).

### Verified (2026-12-11, M9.4)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean;
  `cargo test --workspace`: **401 passed, 0 failed** across 35 test binaries +
  15 doc-test blocks (50 test targets).
- `cargo ndk -t arm64-v8a check -p mp_android -p mp_audio`: green after
  `mp_platform` stopped listing `mp_core`.
- `mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600 --seed
  42 --json` still dispatches to the game binary: 174 entities,
  `state_hash f55156021c8928ca`.

### Fixed (2026-12-11, M9.4)

- **Forward-compatible chunk splitting.** The six `chunks_exact` /
  `chunks_exact_mut` sites in `mp_platform`, `mp_audio` and `mp_tools` use
  slice `as_chunks` / `as_chunks_mut` (stable since Rust 1.88), so the tree is
  free of `chunks_exact_to_as_chunks` warnings on newer toolchains while it
  still builds at MSRV `1.96`.
- **A manifest-less scene never borrows an ancestor workspace.**
  `compiled_runner` expands `[workspace] members` only for the directory the
  search started in. A scene under the engine checkout no longer dispatches to
  `examples/m2_arcade`; `examples/m2_arcade/scenes/game.scene.json` still
  resolves through that example's own `[package]`.
- **Manifest warnings removed.** The unused `anyhow` and `ndk`
  `[workspace.dependencies]` entries and the unused
  `[workspace.package] repository` key are gone, and `mp_platform` no longer
  lists `mp_core`, which nothing in it uses. `ndk` stays pinned in
  `mp_android`, which needs the `rwh_06` feature.

### Fixed (2026-12-11, M9.3)

- **`mp snap` dispatches scene files.** `compiled_runner` now walks up from a
  scene file to the nearest `Cargo.toml`, so
  `mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600`
  runs Star Sweeper (174 entities, `f55156021c8928ca`) instead of rendering
  the 30 static entities. A directory argument resolves its project scene
  first, so `--scene examples/m2_arcade` works too.
- **Clippy clean at the declared MSRV.** `rust-version` is `1.96`, matching
  edition-2024 let chains and the verified toolchain; the resulting
  `collapsible_if` / `manual_slice_fill` / `manual_is_multiple_of` lints are
  fixed workspace-wide (`WidgetSet::clear` uses `fill(None)`).
- **`unmeasured_labels` on the UI summary.** `mp snap --json` now reports how
  many labelled widgets had no font to measure, so a non-zero value marks
  `problem_count` as a lower bound.
- **`--verbose` on `mp new` and `mp bench`.** Every budgeted command now
  accepts the flag.

### Hardened (2026-12-11, M9.2)

- **Exact stdout budget admission.** `json_budget::enforce` now inserts each
  candidate container, pretty prints the whole object and rolls the insert back
  when the bytes no longer fit, instead of estimating a size at depth zero.
  `payload_truncated` is emitted only when something was actually withheld, so
  `"payload_truncated": true` with `"omitted_bytes": 0` can no longer happen.
  Regression tests cover a 700-object array and 50 long validation errors.
- **A failed music open keeps the stream ring.** `MusicStream::open_ogg_checked`
  returns `(OggError, Producer<StereoFrame>)` on failure, so
  `GameApp::open_music_stream` hands the feed back and a bad track cannot block
  the next one.
- **Music pump errors are kept.** `MusicStage::record_error` logs once, marks
  the stage errored and stops retrying; `GameApp::music_error()` exposes the
  failure instead of the tick loop discarding it.
- **Cross-platform asset separators.** `normalize_asset_path` splits both sides
  on `/` and `\` before collapsing `.` / `..`, so a Windows-authored
  `..\..\escape.rgba` clamps on a Unix host exactly as it does on Windows.
- **`--verbose` on every budgeted command.** `mp validate`, `mp sim`, `mp diff`,
  `mp doctor` and `mp schema digest` accept `--verbose` and lift the 32 KB
  stdout cap, matching `mp snap`; the `mp_runner` host honours it for `sim`.
- **`mp diff` never reports success on divergence.** The `--json` envelope
  reports `"ok": total == 0`, so exit `3` is never mistaken for a pass.
- **`mp bench` names its profile.** `--json` adds `profile`, and a debug build
  reports `timing_gate_applies: false` with a note instead of failing the
  release timing gate with exit `4`.
- **Fail-loud UI diagnostics.** A labelled screen with no font warns
  `text metrics unavailable: no font resolved`, and a tree past
  `MAX_WIDGETS = 64` warns `widget cap (64) exceeded: N widget(s) dropped`;
  `WidgetSet` counts the drops without allocating.
- **Docs, Linux setup and index.** Test counts and dates are reconciled,
  `libasound2-dev` + `pkg-config` are noted for Linux hosts, and the widget
  cap, `--verbose`, `mp snap --scene` dispatch and release-only `mp bench`
  gates are documented.

### Verified (2026-12-11, M9.3)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test --workspace`: **400 passed, 0 failed**
  across 35 test binaries + 15 doc-test blocks (50 test targets); **7/7**
  `--release` zero-allocation suites at 0 heap bytes.
- `mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600 --seed
  42 --json` reports 174 entities and `state_hash f55156021c8928ca` (the same
  count as `mp sim` with `--input`); the directory form reports the same.
- `mp bench --quads 16 --frames 2 --json --verbose` exits `0`.

### Verified (2026-12-11, M9.2)

- `cargo test --workspace`: **396 passed, 0 failed** across 35 test binaries +
  15 doc-test blocks (50 test targets); **7/7** `--release` zero-allocation
  suites at 0 heap bytes. Clippy was **not** measured clean at `4a46238`: it
  was first verified clean across all targets at M9.3 on `1.96`, and on both
  `1.96` and current stable at M9.4.
- Determinism: `mp sim --ticks 600 --seed 42 --input
  examples/m2_arcade/test-input.json` prints `1781c3e031c5840f` (174 entities);
  the fresh-scaffold test still asserts `04f1d8d81584f121`.
- `cargo ndk -t arm64-v8a check -p mp_android -p mp_audio` green; the Android
  `cargo tree` has 0 host-only crates for `m2_arcade`, `m4_hybrid_3d` and
  `mp_player`.
- `m2_arcade` base release APK **4,484,226 B** (515,774 B under the decimal
  ceiling);
  `scripts/verify-16kb.ps1 -Apk <apk>` PASS and
  `scripts/verify-feature-gating.ps1 -Apk <apk> -Expect none` PASS.

### Hardened (2026-12-10, M9.1)

- **Stdout budget measured on the printed bytes.** `json_budget::enforce`
  serialises with `to_string_pretty`, so the 32 KB bound holds on the exact
  bytes `mp` prints; oversized scalar strings are shortened until they fit,
  and the envelope key is `payload_truncated` so `mp validate` / `mp diff`
  keep their own `truncated` field.
- **Blank snaps keep their PNG.** `mp snap` (CLI and the `mp_runner` host)
  writes `--out` before returning exit `1` on a blank frame, so the frame can
  be inspected.
- **`verify-16kb.ps1 -SoOnly`.** It now runs the real `LOAD`-segment check on
  `-So` and skips only the APK/AAB sections; `-SoOnly` without `-So` exits
  non-zero.
- **Automatic music pumping.** `GameApp::step` pumps the stream with a budget
  sized from `AudioClock::frames_rendered()` (`DEFAULT_PUMP_BUDGET` floor,
  `MAX_PUMP_BUDGET` ceiling), so a dropped frame never starves playback. The
  pump is inert when no stream is open, so the locked hashes are unchanged.
- **Restartable streams.** `AudioHandle::return_stream_feed`,
  `AudioCommand::StopStream` and `GameApp::stop_music` let one app play several
  tracks; `MusicStream::into_feed` hands the ring back to the handle.
- **Storage `list_failed`.** A failed directory listing answers
  `{"error":"list_failed"}` and decodes to `StorageReply::ListFailed` instead
  of looking like a corrupted key.
- **Smaller hot paths.** UI image auto-size and `WidgetSet::widget_for_node` no
  longer scan per node, `mp_render_2d::LayoutEngine` is re-exported at the
  crate root, 44.1 kHz packets reserve their resampled size and the
  `MusicStream` debug field says `free_slots`.
- **Self-asserting Star Sweeper hash.** `m2_arcade`'s test suite asserts
  `1781c3e031c5840f` at 600 ticks / seed 42 with `test-input.json`.
- **Stable allocation gate.** The `mp_runtime` zero-allocation suite counts
  only the measuring thread, so libtest output can no longer flake the gate.

### Verified (2026-12-10, M9.1)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test --workspace`: **385 passed, 0 failed**
  across 35 test binaries + 15 doc-test blocks (50 test targets); **7/7**
  zero-allocation suites report 0 heap bytes.
- Determinism: `mp sim --ticks 600 --seed 42 --input
  examples/m2_arcade/test-input.json --expect 1781c3e031c5840f` prints
  `1781c3e031c5840f` (174 entities); the fresh-scaffold test still asserts
  `04f1d8d81584f121`.
- `scripts/verify-16kb.ps1 -SoOnly -So <m2 libm2_arcade.so>` prints `4 LOAD
  segments, 0 misaligned` and PASS; `-SoOnly` alone exits 1.
- `m2_arcade` base release: APK **4,482,562 B**, AAB **8,789,470 B**,
  symbols **3,899,269 B**. `verify-16kb.ps1 -Apk -Aab` PASS (517,438 B under
  the decimal ceiling, 16 KB `LOAD` + zipalign clean), feature gating
  `-Expect none` PASS on both, `verify-release-artifacts.ps1` PASS.
- `verify-android-launch.ps1 -ExpectBridge -TestBack -StorageProbe` PASS on a
  Galaxy A24 (process alive and resumed, non-blank screenshot, Vulkan adapter
  Mali-G57 MC2, AAudio stream open, storage probe acknowledged).
- `cargo ndk -t arm64-v8a check -p mp_android -p mp_audio` green; the Android
  `cargo tree` has 0 host-only crates for `m2_arcade`, `m4_hybrid_3d` and
  `mp_player`.

### Added

- **Agent-first CLI reports.** `mp snap --json` is summary-first: the `ui`
  block reports `widget_count` / `problem_count` plus only the first few
  problems and warnings unless `--verbose` is passed, and the 32 KB stdout
  budget (`json_budget`) is bypassed only in verbose mode. New
  `mp diff <a> <b>` compares two snapshots field by field (`--limit`, `--json`)
  and exits `3` on divergence, and `mp schema digest` prints a compact,
  name-sorted component/field digest as text or `--json`.
- **Reproducible UTC dates.** `mp sim --date YYYY-MM-DD` pins the observed date;
  headless sims default to `2026-01-01`, while Android and the desktop preview
  use live UTC. `GameApp::{utc_date, set_utc_date_override, utc_day_index,
  daily_seed}` and `mp_runtime::calendar` back daily seeds.
- **Sub-frame input timestamps.** `TouchEvent::timestamp_us` carries the
  Android `MotionEvent` time (microseconds) and a desktop monotonic clock; a
  replay script that omits it derives `tick * 1_000_000 / 60`, so existing
  locked hashes are unchanged.
- **Tactile haptics.** `HapticPrimitive` (`Tick`, `Click`, `LowTick`, `Thud`,
  `HeavyImpact`) plus `MessageId::HAPTIC_PRIMITIVE` (`0x000F`, two bytes
  `[primitive, round(intensity*255)]`). `EngineShim.performHapticPrimitive` uses
  API 30+ `VibrationEffect.Composition` with a `createOneShot` fallback, and the
  `VIBRATE` permission ships in the manifest.
- **Latency-aware audio clock and OGG streaming.** `mp_audio::clock::AudioClock`
  tracks rendered frames, device latency and a calibration offset so
  `audible_time_us()` reflects what the player hears. `LinearResampler` streams
  44.1 kHz sources into the 48 kHz mixer. `VorbisReader`/`decode_ogg` decode
  with `lewton` on the game thread only, and `MusicStream`/`StreamSink` stream a
  whole track through a lock-free `rtrb` ring: `MusicStream::pump(budget)`
  resumes mid-packet from a retained source buffer, so the audio callback's
  `pull` never allocates. `MusicStage` drives the pump from the 60 Hz tick, and
  `AudioHandle::play_at_frame` schedules a clip on a future sample frame.
- **Capsule and line primitives.** `QUAD_SDF_SHAPE_CAPSULE` adds a stadium SDF
  to the 2D pipeline with `QuadInstance::{capsule, capsule_glow, line}`. The
  glow halo is composited from `corner_radii.y` and the model matrix carries the
  pad, so `params.y` stays free; `QuadInstance` remains 160 B.
- **UI images.** `WidgetDef::Image` (`sprite`, optional `atlas`, `width`,
  `height`, `tint`) draws one baked atlas frame. A shared `ui::ui_tree_for(app)`
  resolves the frame and auto-sizes from it for `mp snap`, the desktop preview
  and the Android player alike; an atlas referenced only by a UI image is now
  loaded with the scene.
- **Versioned saves.** `VersionedSave<T>` / `SaveError` stamp a `version` beside
  the payload and reject a mismatch instead of misreading an old slot;
  `MemoryStorage::{save_versioned, load_versioned}` wire it to the
  deterministic store. `Snapshot`/`SnapshotEntity` now read back from JSON (the
  `$schema` field is advisory), so a dumped state can be loaded and diffed.
- **Seventh hot-loop suite** `zero_allocation_stream`: warmed `StreamSink::pull`
  allocates 0 heap bytes while `MusicStream` refills the ring.

### Verified (2026-12-11)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test --workspace`: **382 passed, 0 failed**
  across 35 test binaries + 15 doc-test blocks (50 test targets); **7/7**
  zero-allocation suites report 0 heap bytes.
- Determinism: Star Sweeper `1781c3e031c5840f` (600 ticks, seed 42,
  `test-input.json`, 174 entities) and the fresh `2d-arcade` scaffold
  `04f1d8d81584f121` unchanged; `cargo ndk check` green for the base, AdMob,
  LevelPlay, Billing and Play Games feature sets.
- Release artifacts (arm64-v8a, `4/4` `LOAD` at `0x4000`,
  `zipalign -c -P 16 4` PASS, size + DEX/manifest feature gates PASS,
  apksigner/jarsigner PASS): `m2_arcade` APK **4,396,162 B** and AAB
  **8,595,520 B**; `m4_hybrid_3d` APK **4,031,850 B**; fresh `--template rust`
  APK **4,325,190 B** — all under the 5,000,000 B ceiling.
- Android runtime: launch gate PASS on a Galaxy A24 (process alive, resumed,
  non-blank screenshot, Vulkan adapter, AAudio stream opened, no fatal logcat).
- `tests/fixtures/tone.ogg` is absent from both the APK and the AAB.
- `mp bench` (release, 2,000 quads × 600 frames): 0.2918 ms average batch
  build, 0.7599 ms p95 frame.

---

M6: UMP consent, Play Games snapshot saves, desktop preview overlays and
template/feature parity (on top of M5 scaffolding, storage and UI layout).

### Added

- **`mp new` scaffolds a buildable Android app.** A fresh project now contains
  `mp_host.json` and a complete `android/` Gradle shell (settings, app build
  script, manifest, theme, ProGuard rules, backup rules, Gradle wrapper and
  Java bridge), so `mp build android --release` works without hand-written
  build files.
- **Data-only player host** (`crates/mp_player`): projects without a
  `Cargo.toml` build through this `cdylib`, which reads `mp_host.json`
  (`{"scene": ..., "seed": ...}`), loads the packaged scene and renders it.
  The same crate provides a headless binary for CI.
- **`--template rust`**: a standalone Cargo project (`cdylib` + host binary)
  with the engine as absolute path dependencies, an empty `[workspace]` and the
  16 KB `.cargo/config.toml`, so custom Rust systems build in place.
- **Back press**: `MessageId::BACK_PRESS (0x0006)` from
  `MainActivity.onBackPressed()`; the player answers with
  `EXIT_TO_HOME (0x0008)` → `Activity.moveTaskToBack(true)`.
- **Encrypted storage** (`StorageCrypto.java` + `mp_platform::storage`):
  AES-256-GCM with an `AndroidKeyStore` key (256-bit, `GCMParameterSpec(128,
  iv)`, `setRandomizedEncryptionRequired(true)`), one `AtomicFile` per value in
  `files/secure/`, no `androidx.security:security-crypto`. Commands
  `0x0009–0x000C` and the `STORAGE_EVENT (0x0007)` reply carry UTF-8 JSON with
  hex values; a `corrupted` reply marks the key and a later `save`/`delete`
  clears the mark. Keys are validated (1–64 bytes of `[A-Za-z0-9._-]`).
- **`crates/mp_ui`**: GPU-free `taffy` layout with a reusable `LayoutEngine`
  that caches its solution, plus `mp_runtime::UiTree`. `mp_render_2d::ui`
  re-exports the same API, so existing render code is unchanged.
- **UMP consent** (`0x0014..=0x0017`): `AdService::{request_consent,
  consent_status, show_privacy_options}` with `PlatformEvent::ConsentEvent`.
  The base build installs a no-op `ConsentBridge`; Google UMP is compiled in
  only with an ad provider.
- **Play Games snapshots** (`0x0038..=0x003A`, results on `0x003F`):
  `GameServices::{snapshot_open, snapshot_read, snapshot_commit}` with
  `SnapshotConflictPolicy` (most-recently-modified / longest-played /
  latest-value), on the real GPGS v2 `SnapshotsClient` API.
- **Desktop preview overlays**: `--overlays safe-area,collisions,fps,ui` with
  `F1`–`F4` toggles, `Space` pause and `Period` single-step.
- **Template parity**: `mp_player` forwards `monetization-admob`,
  `monetization-levelplay`, `billing-googleplay` and `play-games`; fresh
  projects now declare every manifest placeholder the feature manifests need.
- **Sixth hot-loop suite** `zero_allocation_ui`: 1,000 warmed
  `UiTree::update` layouts allocate 0 heap bytes.

### Verified (2026-12-09)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --
  -- -D warnings`: clean; `cargo test --workspace`: **229 passed, 0 failed**.
- Release APKs (arm64-v8a, `4/4` `LOAD` at `0x4000`, `zipalign -c -P 16 4`
  PASS, size + feature gates PASS): `m2_arcade` base **4,171,878 B**,
  `m2_arcade` play-games **4,309,359 B**, `m2_arcade` admob **6,191,073 B**,
  `m4_hybrid_3d` base **3,841,110 B**; fresh `mp new` (2d-arcade) base
  **4,250,106 B** / play-games **4,387,587 B**, fresh `mp new --template rust`
  base **4,248,958 B** / play-games **4,386,431 B**.
- Determinism: Star Sweeper `1781c3e031c5840f` and fresh-scaffold
  `04f1d8d81584f121` unchanged.
- 6 zero-allocation suites PASS (`mp_audio`, `mp_render_2d`, `mp_render_3d`,
  `mp_runtime`, `mp_runtime/zero_allocation_ui`, `m2_arcade`).
- The on-device launch gate (`verify-android-launch.ps1`) was not run: no ADB
  device was attached at verification time (`adb devices` empty).

### Changed

- `MessageId` core range now covers `0x0006–0x000C` (back press, storage
  event, exit-to-home, storage commands).
- `StorageService` gained `read`/`save`/`delete`/`list` (default no-ops), so
  existing backends keep compiling.
- Both example Android shells (`m2_arcade`, `m4_hybrid_3d`) gained
  `EngineShim`/`EventIds`/`StorageCrypto`, back-press handling and storage
  backup rules; `m4_hybrid_3d` now exports `android_on_create`.
- Internal workflow docs moved to a line-free internal code index and a
  review-cursor file; the engine agent rules now state the navigation,
  review-file and git rules. None of these are mirrored to the public repo.

### Fixed

- **Encrypted storage round-trip on device** (`StorageCrypto.java` in both
  examples and the `mp new` template): `write()` passed a caller-generated IV
  to `Cipher.init(ENCRYPT)`, which KeyMint/Keystore2 rejects for keys created
  with `setRandomizedEncryptionRequired(true)` ("Caller-provided IV not
  permitted"). The write failed, the `corrupted` reply was swallowed silently
  on both sides, and the launch gate's storage probe never fired. The cipher
  now generates the IV and `cipher.getIV()` is persisted (decryption still
  passes the stored IV). Storage errors are now logged with the throwable in
  `EngineShim`, and the example/player hosts log every probe reply outcome.
- **Template ProGuard kept the JNI entry point away**: the template rule
  `-keepclassmembers class *MainActivity` did not match the scaffolded
  fully-qualified `MainActivity`, so R8 removed `getEngineShim()` and the
  bridge failed to install (`MethodNotFound`) in fresh `mp new` projects.
  The template now uses `-keep class **.MainActivity { *; }` (like the
  examples), and `StorageCrypto` is kept whole in all shells.
- **On-device verification is no longer skipped when no phone is plugged
  in**: `verify-android-launch.ps1` wakes the device and, when `adb devices`
  is empty, boots the first AVD (`emulator -list-avds`); `AGENTS.md` requires
  the same resolution instead of skipping on-device gates. Verified
  2026-12-10 on a USB Galaxy A24: `m2_arcade`, `m4_hybrid_3d` and a fresh
  `mp new` probe all `RESULT: PASS` including `storage probe ok`, back-press
  survival and the `4/4` `0x4000` + `< 5,000,000 B` gates.

### Added (M7)

Visual polish, styled UI, auto-wired effects, production audio and agent
token-efficiency foundations (engine only; no example game).

- **Single-import prelude** (`mp_runtime::prelude`): one
  `use mp_runtime::prelude::*;` for math, ECS, runtime, UI, audio, storage
  and platform types; `--template rust` scaffolds use it from the start.
- **SDF visual extensions**: ring and circular-arc shapes plus same-pass
  soft drop shadows (`QuadInstance::ring/arc/sdf_shadowed`) inside the
  existing 160-byte instance layout — legacy quads are pixel-identical.
  `ShapeSdf` gained omit-when-default `shadow_feather`/`shadow_offset`/
  `shadow_strength` fields.
- **MSDF text layout** (`layout_text_opts_into`): word wrap with a
  character-break fallback for over-long words, `...` ellipsis truncation
  and shrink-to-fit auto-sizing, returning compact metrics.
- **Styled UI renderer**: `UiTheme` (dark/light + sparse JSON overrides)
  with zero-allocation Base/Scroll/Overlay emission for buttons, toggles,
  sliders, scroll containers and text; stacked modals (depth 6), a
  non-blocking toast queue, and a tutorial spotlight cutout. Identical
  rendering on Android, desktop preview and headless `mp snap`.
- **Text-first UI diagnostics**: `mp snap --json` (CLI and compiled-game
  runner) reports per-widget rects with `truncated` / `overflowed` /
  `out_of_bounds` flags and warnings when the scene declares a `ui` tree.
- **Auto-wired effects**: scene `tweens`, `particle_emitters`,
  `transitions` and new `flipbooks` definitions are stepped in the 60 Hz
  tick and emitted from `GameApp::quads_into` (empty = inert, hashes
  unchanged).
- **Audio buses, pitch and WAV**: `AudioBus::{Sfx, Music}` with ramped
  gain/mute (stored gain survives muting; `PlayMusic` routes to Music),
  per-voice pitch variation, and a dependency-free PCM16/float32 WAV
  decoder (`ClipBank::add_wav`).

### Verified (2026-12-10, M7)

- `cargo fmt --all -- --check`, clippy `-D warnings` and
  `cargo test --workspace` (**267 passed, 0 failed**) clean.
- 6/6 release zero-allocation suites at 0 heap bytes; determinism hashes
  `1781c3e031c5840f` (m2_arcade) and `04f1d8d81584f121` (fresh 2d-arcade
  and m7rust templates) unchanged; Android `cargo tree` clean on
  `m2_arcade` and `mp_player`.
- Base release APKs (arm64-v8a, `< 5,000,000 B`, `4/4` `0x4000` +
  zipalign PASS, feature-gating `-Expect none` PASS): `m2_arcade`
  **4,363,318 B**, `m4_hybrid_3d` **4,010,534 B**, fresh data template
  **4,293,602 B**, fresh rust template **4,292,943 B**.
- On-device gates on the auto-booted AVD (`-NoInput -TestBack
  -StorageProbe`): all four APKs `RESULT: PASS` including
  `PASS: storage probe ok`. The USB phone's panel captured black for
  every app (including Settings) during this session, and the headless
  AVD never grants window focus, so the focus-gated swipe assert was
  skipped via `-NoInput`; a pre-M7 bisect build (`a92408a`) reproduced
  the identical frozen-frame behaviour, confirming it is pre-existing
  environment behaviour, not an M7 regression.

### Added (M8)

Google Play shipping parity and token-lean external-user onboarding
(engine foundations only; no example game).

### Added

- **Banner ads** (AdMob adaptive + LevelPlay, feature-gated): load/show/
  hide/destroy on wire IDs `0x0018–0x001C`; `BANNER_EVENT` reports the
  rendered banner height in physical pixels for HUD clearance. Base
  builds contain no banner code.
- **Typed service decoders** (`mp_platform::replies`): `decode_ad_reply`,
  `decode_banner_reply`, `decode_consent_reply`, `decode_billing_reply`,
  `decode_auth_reply`, `decode_gpgs_op_reply` — golden-payload tested,
  re-exported in `mp_runtime::prelude`. `EngineShim::flush_storage()`
  documents the Pause auto-save path.
- **Store metadata & adaptive icons**: `[android]` gained `app_name`,
  `orientation` (`Option`, falls back to `[game]`), `icon_foreground`,
  `icon_background` (`#RRGGBB` or PNG) with validation; `mp build android`
  syncs adaptive-icon resources (cleaning up the opposite background
  flavour) and pre-seeded defaults keep standalone `gradlew` builds working.
- **Play Console artifacts**: release builds emit
  `native-debug-symbols.zip` (`SYMBOL_TABLE`); `mp build android --json`
  reports `apk_path`/`aab_path`/`symbols_path` (+bytes) and version fields.
- **Quiet bounded CLI**: build failures return `{ok:false, log_path,
  error_excerpt}` (≤20 lines) with nothing forwarded on success;
  `mp validate --json` errors carry self-explaining `hint`s (valid fields
  and enum values) and cap at 50 errors.
- **Release audit gates**: `verify-16kb.ps1 -Aab` (extracted `.so` readelf
  + protobuf manifest presence), `verify-feature-gating.ps1 -Aab`
  (`base/dex` + protobuf manifest), new `verify-release-artifacts.ps1`
  (aapt2 `targetSdkVersion 36` + orientation, apksigner, jarsigner,
  symbols zip at the real AGP path).
- **Onboarding**: token-lean `mp new` pack (≤40-line root `AGENTS.md` +
  `.agents/skills/mindpalace/` routing SKILL + 5 references), standalone
  engine resolution (`--engine-path` → `MINDPALACE_HOME` → compiled-in →
  recorded; `mp doctor --record-engine-path`), and `docs/GAME_DEV_GUIDE.md`.

### Changed (measured)

- **ProGuard size recovery**: apportioned by rebuild — `42d97ba` APK
  4,337,538 B (DEX 632,200) → `5b6dd4e` 4,338,562 B (DEX 633,380; the
  storage-fix keeps cost ~1.2 KB, not ~166 KB) → M7 `9911637` 4,363,318 B
  (DEX flat, native growth). Member-specific keeps now recover DEX
  633,380 → 633,168 B with bridge + storage probe verified on AVD.

### Verified (2026-12-10, M8)

- fmt/clippy/workspace tests clean (**283 passed**); 6/6 `--release`
  zero-allocation suites at 0 heap bytes; determinism hashes
  `1781c3e031c5840f` (m2), `04f1d8d81584f121` (fresh 2d-arcade scaffold
  and m8ext ×2) unchanged; Android `cargo tree` clean.
- Base release artifacts (arm64): `m2_arcade` APK **4,366,302 B**;
  `m8ext` APK **4,295,706 B**, AAB **8,465,215 B**, symbols
  **3,760,236 B** — `verify-16kb` (APK + `-Aab`), feature-gating
  `-Expect none` (APK+AAB) and `-Expect admob` (APK+AAB), and
  `verify-release-artifacts` all PASS. Feature builds admob/levelplay/
  play-games verified with their gating expectations.
- Launch gates on the auto-booted AVD (`-NoInput -TestBack
  -StorageProbe`): `m2_arcade` and `m8ext` `RESULT: PASS` including
  `PASS: storage probe ok` (the USB phone was unplugged this session;
  it passed `RESULT: PASS` once unlocked after M7, the earlier black
  capture being the lock screen).

### Hardened (2026-12-10, M8.5)

- **Packaging gate fails closed**: `mp build android` parses the `Align` column
  of every ELF `LOAD` segment (never substring matches), checks every `.so`
  under each `jniLibs/<abi>/`, and requires `zipalign` on release APKs. A
  missing tool or unparsable segment fails with exit 4 and names the paths it
  searched. The same checks apply to `verify-16kb.ps1`, including the AAB path.
- **CLI contracts**: `--help`/`--version` exit 0, argument errors exit 1, and
  `--expect` divergence is reported before any success JSON (exit 3) with
  `expected`/`actual`/`state_hash`. `mp sim --timings` is the only way to get
  `elapsed_ms`; default `--json` output is byte-identical between runs.
- **Storage bridge**: `list` decodes the `<base64>.bin` stems back to the
  original keys, missing/malformed payloads reply `{"error":"bad_payload"}`,
  invalid keys reply instead of disappearing, and the storage executor is shut
  down in `onDestroy` with `RejectedExecutionException` handled.
- **Audio/JNI teardown**: AAudio waits for the stream to leave `STOPPING`
  before `AAudioStream_close`; critical events (Back, audio-focus loss) are
  latched even when the ring buffer is full and drained by `poll_event`.
- **Determinism hardening**: `next_range` spans are computed in `i64` (full
  `i32` ranges no longer overflow); `FixedClock::time_seconds` derives from the
  tick instead of accumulating rounding drift; NaN/infinity in registered
  components stay distinct from `null` in the canonical snapshot hash;
  duplicate component registrations warn; replay scripts carry `pointer_id`;
  UI emission no longer expects on a slot it already matched.
- **Scaffold icons**: `mp new` now seeds the default adaptive launcher icons
  (`mipmap-*`, foreground PNG, background colour) so a generated Android shell
  links with aapt2 out of the box.
- Public mirror publishing includes `verify-feature-gating.ps1` and
  `verify-release-artifacts.ps1` into the public mirror.

### Hardened (2026-12-10, M8.6)

- **Certification scripts fail closed.** `verify-release-artifacts.ps1` now
  requires at least one of `-Apk`/`-Aab`, asserts every badging field
  (package, versionCode/versionName, targetSdkVersion 36, `arm64-v8a` native
  code), prints `SKIPPED:` for omitted checks and turns them into failures
  under `-Strict`, and finds `jarsigner` via `JAVA_HOME`, `PATH`, the `java.exe`
  directory or the usual JDK/Android Studio roots. `verify-16kb.ps1` no longer
  defaults to `m0_surface`: `-Apk`/`-Aab`/`-So` audit any project, the APK's
  `lib/arm64-v8a/*.so` are extracted and aligned-checked straight from the
  archive, and a missing APK or `zipalign` is a failure. `-SoOnly` and
  `-SkipSizeGate` cover single-library and feature builds.
  `verify-feature-gating.ps1` fails closed on empty DEX/manifest buffers and
  scans whole buffers with `Encoding.GetEncoding(28591)`/UTF-16 string search
  instead of per-byte loops (multi-MB DEX in ~270 ms).
- **Skill pack can no longer rot.** `mp_runtime::prelude` re-exports `ClipBank`
  and `std::sync::Arc`, and `crates/mp_runtime/tests/prelude_skill_pack.rs`
  compiles the `rust-api.md` `MyGame` skeleton with only
  `use mp_runtime::prelude::*;`.
- **Self-asserting scaffold baseline.** A new `mp_cli` test builds the starter
  scene, steps 600 ticks at seed 42 and asserts `04f1d8d81584f121`, so a scene
  or system-registration edit fails `cargo test` instead of silently
  invalidating the documented hash.
- **Cross-platform engine root.** `recorded_root_path()` resolves
  `%LOCALAPPDATA%\MindPalace`, `~/Library/Application Support/MindPalace` and
  `$XDG_CONFIG_HOME/mindpalace` (falling back to `~/.config/mindpalace`), with
  unit tests for every branch.
- **Ad adapters are thread-safe and speak one vocabulary.** LevelPlay caches
  are `ConcurrentHashMap`, AdMob's ad fields are `volatile`, and
  `EngineShim.onDestroy()` destroys the banner through the bridge instead of
  leaking the view. Both providers emit `loaded`, `load_error`, `shown`,
  `show_error`, `hidden`, `destroyed` and `clicked` (LevelPlay's
  `onAdDisplayFailed` is now `show_error`, AdMob's `onAdOpened` is `shown`), and
  rewarded callbacks carry explicit `reward_type` + numeric `amount`.
  `decode_ad_reply` reads those fields directly and still parses the legacy
  `detail` string.
- **`openUrl` cannot crash the UI thread.** `ActivityNotFoundException` and
  `SecurityException` are caught and logged in all three Java shells.
- **`bad_payload` is attributed.** The storage reply carries `key` when the
  rejected command named one and decodes to
  `StorageReply::BadPayload { key: Option<String> }`.
- **Docs and skill pack reconciled**: the `ui.widgets[].widget` index is
  documented as positional layout order (not a stable id), `ARCHITECTURE.md`
  states that `mp_ui` owns layout and `mp_render_2d` only re-exports it, and
  `MpWorld::ids()` ordering is distinguished from raw `hecs` archetype
  iteration. `CLI_REFERENCE.md` gains `--timings`, `mp new --json`,
  `sensor` orientation and `aab_path`/`symbols_bytes`; `ANDROID_AND_MONETIZATION.md`
  now has one dated artifact table, the full `MessageId` table and the
  `bad_payload` storage shape.

### Verified (2026-12-10, M8.6)

- fmt/clippy clean; `cargo test --workspace` **304 passed, 0 failed** (48
  binaries); 6/6 `--release` zero-allocation suites at 0 heap bytes; locked
  determinism hashes `1781c3e031c5840f` (m2_arcade + `test-input.json`) and
  `04f1d8d81584f121` (fresh `2d-arcade`) unchanged.
- Gate negative tests: `verify-release-artifacts.ps1` with no arguments exits
  1; `verify-feature-gating.ps1 -Apk <aab>` exits 1 on the empty-DEX
  fail-closed path; `verify-16kb.ps1 -Apk <apk> -Aab <aab>` passes on a fresh
  `mp new --template rust` project without `-Example`; APK and AAB
  `-Expect none` scans plus the full artifact audit all PASS.
- Base release APKs (arm64-v8a, 16 KB + zipalign PASS): `m2_arcade`
  **4,385,246 B**, `m4_hybrid_3d` **4,014,018 B**, fresh
  `mp new --template rust` **4,298,110 B**.
- On-device launch gate on the attached phone (`-ExpectBridge -TestBack
  -StorageProbe`): `RESULT: PASS`, including `storage probe ok`, `back press
  reached the engine` and `JNI bridge installed`.

### Verified (2026-12-10, M8.5)

- fmt/clippy clean; `cargo test --workspace` **299 passed, 0 failed**; 6/6
  `--release` zero-allocation suites at 0 heap bytes; locked determinism hashes
  `1781c3e031c5840f` and `04f1d8d81584f121` unchanged; Android `cargo tree`
  has no host-only crates for `m2_arcade`, `m4_hybrid_3d` or `mp_player`.
- Base release APKs (arm64-v8a, 16 KB + zipalign PASS): `m2_arcade`
  **4,385,118 B**, `m4_hybrid_3d` **4,013,762 B**, fresh
  `mp new --template rust` **4,297,981 B**; feature-gating `-Expect none`
  PASS (no SDK classes in the base APK).
- On-device launch gate on the attached phone (`-TestBack -StorageProbe`):
  `RESULT: PASS`, including `storage probe ok` and `back press reached the
  engine`.

## [0.1.0] - 2026-12-08

Initial public release. MindPalace M0–M4 engine, reference examples and
public documentation.

### Added

- **M0 — Android surface lifecycle proof** (`examples/m0_surface`,
  `com.mindpalace.m0`): `GameActivity` host with a `wgpu` surface that is
  destroyed and recreated on every lock/unlock while the device/queue survive;
  16 KB-aligned arm64 APK ~3.9 MB.
- **M1 — headless CLI & schema** (`mp new`, `mp validate`, `mp sim`, `mp snap`,
  `mp preview`, `mp doctor`), strict `deny_unknown_fields` scene JSON with a
  versioned JSON schema, deterministic `state_hash` replay with `--expect`,
  desktop `winit` preview with live scene/shader hot reload, host asset bakers
  (`mp bake font|atlas`), and the static compiled-game runner
  (`mp_runner`) with the `0..4` exit-code contract.
- **M2 — 2D renderer, audio, UI & Star Sweeper** (`examples/m2_arcade`,
  `com.mindpalace.m2`): 4-mode instanced quad pipeline (sprite / SDF / 9-slice /
  MSDF text), texture atlases, MSDF fonts, `taffy` safe-area layout, 32-voice
  lock-free zero-allocation audio mixer (AAudio / `cpal` / null), pooled-entity
  gameplay systems, canonical Gradle asset sync, and the playable portrait
  auto-fire **Star Sweeper** (arm64 APK 4,253,590 B; determinism hash
  `1781c3e031c5840f` at 600 ticks / seed 42).
- **M3 — event-driven JNI bridge & feature-gated monetization** (`mp_android`):
  pure-Java `EngineShim` single JNI endpoint with `RegisterNatives` into a
  lock-free `ArrayQueue<PlatformEvent, 256>` and the locked `MessageId` wire
  table (`0x0001–0x003F`); compile-out feature flags for AdMob `25.5.0`, Unity
  LevelPlay `9.6.0`, Play Billing `9.1.0` and Play Games v2 `22.1.0` (admob XOR
  levelplay enforced); DEX + manifest feature-gating scanner; AudioFocus-aware
  notification-shade pause/resume; `mp build android` with `--release --apk
  --aab --json`, 16 KB + `< 5,000,000 B` base size gate, and `--no-daemon`
  Gradle invocation.
- **M4 — opt-in GLES3 3D pipeline** (`crates/mp_render_3d`,
  `examples/m4_hybrid_3d`, `com.mindpalace.m4`): camera/`Mat4` math, lit
  procedural-cube mesh with back-face culling, `Depth24Plus` depth-tested
  pipeline, zero-alloc 128 B/96 B uniforms, the additive `RenderPipeline`
  composition seam in `mp_render` (`render_frame_with_pipelines` — one
  `wgpu::CommandEncoder`, 3D clears + draws, 2D HUD overlays with
  `LoadOp::Load`), and the hybrid example (arm64 APK 3,973,382 B) with a
  headless `--snapshot` PNG mode.
- **Verification harness**: `scripts/verify-16kb.ps1`,
  `scripts/verify-android-launch.ps1` (incl. `-NoInput`),
  `scripts/verify-feature-gating.ps1`, `scripts/stress-lock-unlock.ps1`, plus
  5 `#[global_allocator]` zero-allocation integration suites.

### Verified (2026-12-08)

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: **139 passed, 0 failed**; **5/5** zero-alloc suites with 0 allocations.
- 16 KB: `4/4` `LOAD` segments at `0x4000` for both ABIs of every example;
  `zipalign -c -P 16 4` PASS; base arm64 APKs strictly `< 5,000,000 B`.
- Android runtime: launch gate PASS (process alive, resumed, non-blank
  screenshot, no fatal logcat) and 50/50 lock/unlock stress PASS with constant PID.
- Determinism: Star Sweeper `1781c3e031c5840f` and fresh-scaffold
  `04f1d8d81584f121` unchanged.

[0.1.0]: https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/releases/tag/v0.1.0
