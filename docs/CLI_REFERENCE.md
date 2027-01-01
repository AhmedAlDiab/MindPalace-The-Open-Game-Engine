# `mp` CLI Reference

`sim` resolves seed/date from CLI flags, replay metadata, the owning project's
`[sim].default_seed`/`default_date`, then 42/2026-01-01. Legacy replay files
remain valid. `snap` resolves seed/date from CLI flags, manifest
(`[sim].default_seed`/`default_date`), then 42/2026-01-01.
The nearest project boundary owns the setting;
a nearer Cargo-only project stops inheritance. Preview reads `[window].width`
and `height` as logical window units independently of canvas, snapshot size and
seed. Without `[window]` it starts at 360x800; omitted members of a present
table retain 1080x2400 defaults. Compiled-runner preview also accepts paired
`--window-width` and `--window-height` flags.

The `mp` binary (`crates/mp_cli`) is the single entry point for AI agents and
humans. Build it with `cargo build -p mindpalace-cli --release` (binary:
`target/release/mp`).

## Subcommands

`mp new` validates the derived `game.id` before writing files. Each package
segment must be a valid Java identifier and cannot be a Java keyword.

| Command | Flags | Description |
|---|---|---|
| `mp new <path>` | `--name <N>`, `--template empty\|2d-arcade\|rust\|luau\|3d\|slice`, `--genre arcade\|puzzle\|grid\|card`, `--json`, `--verbose` | Scaffold a project: scene JSON, JSON schema, root agent instructions, `mindpalace.toml`, `mp_host.json` and a buildable `android/` Gradle shell (wrapper included). Outside an engine checkout, Rust/Luau/3D/slice templates emit standalone `crates.io` dependencies; `--json` prints `{ok, path, project, template, android, files_written}` |
| `mp validate [path]` | `--json`, `--verbose` | Validate a project manifest + main scene (strict `deny_unknown_fields`) and referenced assets; `path` may be a project dir or a scene file; media references that are absolute, climb out of the project root or resolve through an escaping symlink are reported as `ASSET_OUTSIDE_PROJECT` and never read; `--verbose` lifts the 32 KB stdout cap |
| `mp test [path]` | `--clippy`, `--filter <EXPR>`, `--release`, `--json`, `--verbose` | Run the owning Cargo scope's tests (root/core/host for a Rust scaffold, only the game package inside the engine checkout) with a compact structured summary: libtest counts, ≤2 compiler/Clippy diagnostics by default (all with `--verbose`), exit `1` for compiler/lint/test failures and `4` for toolchain failures; `--filter` is a literal libtest substring (leading dashes are passed literally); an existing workspace lockfile is honored with `--locked`, a fresh scaffold generates its first lock |
| `mp check [path]` | `--ticks <N=600>`, `--seed <N>`, `--date <YYYY-MM-DD>`, `--input <replay.json>`, `--expect <hash>`, `--expect-state <file>`, `--skip-snap`, `--json`, `--verbose` | One composite gate: `script` when scripting is enabled, Rust stages `fmt → clippy → test` (skipped for data-only projects), then `validate`, `sim` (compiled games dispatch to their host binary; `--expect-state` uses JSON equality) and `snap` in order, preserving the first failing stage's exit code; reports `ui_problems: null` when snap is skipped or the scene has no UI. The matrix stage keeps its unsigned `profile_count` and `violation_count` even on failure, preserves its exit code, and adds matrix violations into top-level `ui_problems` once |
| `mp checkpoint save <id> [path]` | `--json` | Save tracked scenes, scripts, goldens, and baseline hash files under `.mp/checkpoints/<id>/` without touching `.git` |
| `mp checkpoint restore <id> [path]` | `--json` | Restore a saved checkpoint byte-for-byte without touching `.git` |
| `mp checkpoint diff <id> [path]` | `--json` | Diff current tracked project files against a saved checkpoint |
| `mp checkpoint list [path]` | `--json` | List saved local checkpoints under `.mp/checkpoints/` |
| `mp checkpoint delete <id> [path]` | `--json` | Delete a saved checkpoint under `.mp/checkpoints/<id>/` with strict traversal checks |
| `mp checkpoint prune --keep <N> [path]` | `--json` | Deterministically keep the newest `N` checkpoints and delete older ones under `.mp/checkpoints/` |
| `mp graph build [path]` | `--out <file>`, `--check`, `--expect-digest <hex>`, `--strict`, `--timings`, `--json`, `--verbose` | Build or verify the deterministic project knowledge graph (`.mp/graph/graph.json`, `sha256:` digest, incremental cache under `.mp/graph/cache.json`). `--check` exits `3` (`GRAPH_DIVERGED`), `--expect-digest` exits `5` (`GRAPH_DIGEST_MISMATCH`), `--strict` exits `1` (`GRAPH_INCOMPLETE`). Default JSON stays under `2 KB` |
| `mp graph status [path]` | `--out <file>`, `--json`, `--verbose` | Check whether `.mp/graph/graph.json` exists and whether any tracked files changed since the last build (`< 1 KB` JSON) |
| `mp graph query [path]` | `--op <find\|callers\|callees\|blast\|snippet>`, `--symbol <text>`, `--kind <k>`, `--direction <reverse\|forward>`, `--depth <N>`, `--limit <N>`, `--max-bytes <N>`, `--scope <src\|all>`, `--exclude-tests`, `--include-ambiguous`, `--out <file>`, `--allow-stale`, `--json`, `--verbose` | Query `.mp/graph/graph.json` deterministically across scene, Rust AST, and Luau code edges (`--scope`, `--exclude-tests`, `--include-ambiguous`); fails closed with exit `1` (`GRAPH_STALE`) unless `--allow-stale` |
| `mp map [path]` | `--json`, `--verbose` | Project index limited to the scene, referenced assets and owning Cargo packages: normalized scene path, canvas, features, sorted effective-id entities with component names, flattened UI kinds, normalized asset atlas/font/frame references, and Cargo-scoped `src/` package/file/symbol summaries with exact omission counts. Default output stays under 2 KB; `--verbose` lists every entry |
| `mp mcp [path]` | `--tools`, `--read-only`, `--mode open\|cautious\|strict` | Lean 13-tool JSON-RPC 2.0 MCP facade over stdio (`mp_budget`, `mp_check`, `mp_diff`, `mp_explain`, `mp_graph`, `mp_perceive`, `mp_playtest`, `mp_rewind`, `mp_scene_patch`, `mp_schema`, `mp_sim`, `mp_snap`, `mp_validate`) with tool safety annotations (`readOnlyHint`, `destructiveHint`), server-enforced execution modes, and `--tools` schema dump (`<= 8,192 B`) |
| `mp mcp configure <client>` | `claude\|cursor\|codex\|opencode`, `--dry-run`, `--project <dir>`, `--mode <M>`, `--out <file>`, `--json` | Emit MCP client configuration JSON/TOML for supported coding agents |
| `mp explain <code>` | `--json` | Explain a CLI exit code (`0`–`5`) or structured error code with cause, fix, and docs anchor; unknown codes exit `2` |
| `mp capabilities` | `--json`, `--verbose` | Emit the KV-cache-stable CLI manifest: `schema_version`, `schema_digest`, `schema_3d_digest`, `skill_pack`, `features`, `limits`, `exit_codes`, `error_codes`, and `commands` |
| `mp help search <phrase>` | `--limit <N=5>`, `--json`, `--verbose` | Rank `mp` commands by phrase and return matching args, exit codes, and skill-pack reference paths; `mp help [subcommand...]` keeps standard clap help |
| `mp install [path]` | `--apk <FILE>`, `--serial <ID>`, `--launch`, `--json` | Install an Android APK via `adb` and optionally launch the app; fails closed with exit `4` (`error_class: "toolchain"`) when `adb` or target device is unavailable |
| `mp logcat [path]` | `--package <ID>`, `--serial <ID>`, `--lines <N=100>`, `--fatal-only`, `--clear`, `--json` | Read bounded (`<= 32 KB`) package-filtered Android logcat output via `adb`; fails closed with exit `4` (`error_class: "toolchain"`) when `adb` or target device is unavailable |
| `mp save migrate <path>` | `--dry-run`, `--target <N>`, `--migrations <FILE>`, `--json`, `--verbose` | Inspect a save slot or directory corpus, report exact forward migration chains and `touched_fields` without writing, and fail closed listing known versions on unknown, newer, or missing steps |
| `mp scene set <path> <target> <value>` | `--expect-rev <rev>`, `--dry-run`, `--allow-invalid`, `--json`, `--verbose` | Surgically set one target to a complete JSON value: exact entity name, effective numeric id or `#id` (then entity metadata `.id`/`.name` or dotted component fields such as `player.Transform.x`), `@scene[.field...]` (`"@scene background"` aliases `canvas.background`), bare scene fields such as `canvas.width`, or a JSON pointer. `--expect-rev` aborts with exit `5` (`REV_MISMATCH`) on stale content. The edited scene is revalidated (schema + assets) even with `--dry-run`; writes are atomic and bytes are preserved on failure, dry-run and no-op |
| `mp scene patch <path> <patch>` | `--expect-rev <rev>`, `--dry-run`, `--allow-invalid`, `--json`, `--verbose` | Apply an RFC 6902 patch (`add`/`remove`/`replace`/`test` only) with strict pointers and exact numeric equality (large ids are never rounded through `f64`); operations apply in order to a clone, so a failed patch rolls back whole. Validation, `--expect-rev` (exit `5`), and atomic-save rules match `mp scene set` |
| `mp scene undo [path]` | `--dry-run`, `--force`, `--json`, `--verbose` | Restore the previous scene bytes from the single-step atomic `.mindpalace/undo/` snapshot; exits `2` (`NO_UNDO_SNAPSHOT`) when none exists, `1` (`CORRUPT_UNDO_SNAPSHOT`) if corrupt, or `5` (`REV_MISMATCH`) if modified unless `--force` |
| `mp scene stats [path]` | `--strict-assets`, `--json`, `--verbose` | Audit entity, component, UI widget/text, and asset-ref counts (`<= 8,192 B` JSON); asset references resolve scene-relative to each scene file's own directory (including nested and standalone scenes) and must stay inside the project root; exits `3` with `--strict-assets` when any referenced asset is missing or escapes containment |
| `mp scene codegen [path]` | `--lang rust\|luau`, `--out <PATH>`, `--json`, `--verbose` | Emit deterministic `UPPER_SNAKE_CASE` typed Rust (`pub mod entities`, `pub mod ui`) or Luau (`Names.Entities`, `Names.Ui`) constants for scene entity and UI widget names with keyword/digit/collision sanitization and atomic `--out` writes (exits `1` on invalid schema/traversal/symlink, `2` on missing scene) |
| `mp fuzz [path]` | `--ticks <N=10000>`, `--seed <N=42>`, `--max-modal-stall <N=300>`, `--date <YYYY-MM-DD>`, `--repro-out <file>`, `--json`, `--verbose` | Run deterministic headless monkey fuzzing with ddmin delta-shrinking on panic, NaN, or stuck-modal faults. Release-profile builds use `panic = "abort"` and cannot unwind-catch Rust panics via `catch_unwind`; run `mp fuzz` with a debug/unwinding profile to shrink Rust panics |
| `mp perceive [path]` | `--tick <N=0>`, `--seed <N>`, `--input <FILE>`, `--date <YYYY-MM-DD>`, `--json`, `--verbose` | Emit a compact, KV-cache-stable semantic scene graph (`<= 32 KB` JSON) with entities, spatial relations, affordances, UI tree, audio cues, and physics contacts |
| `mp playtest [path]` | `--input <FILE>`, `--ticks <N=600>`, `--seed <N>`, `--stuck-window <N=120>`, `--entity <ID\|NAME>`, `--from <TICK\|SNAPSHOT>`, `--date <YYYY-MM-DD>`, `--out <PNG>`, `--width <N>`, `--height <N>`, `--non-spatial`, `--json`, `--verbose` | Run a deterministic playtest oracle classifying `won \| lost \| stuck \| running`, writing a diagnostic PNG at the terminal or final tick (exit `0` for `won`/`running`, `3` for `lost`/`stuck`). `--non-spatial` skips spatial entity tracking (`tracked_entity` is `null`) and, after ignoring clock fields and raw `state_hash`, uses `playtest_progress()` when available or otherwise compares entities, `script_state`, and resources; stagnation reports `stuck_kind: "no_progress"` with a non-spatial reason, and pause/awaiting-input states reset the stuck window |
| `mp verify` | `--spec <file>`, `--dry-run`, `--json`, `--verbose` | Run a single-process compound verification pipeline from a spec JSON with optional atomic rollback |
| `mp batch <spec>` | `--dry-run`, `--json`, `--verbose` | Alias for `mp verify --spec <file>` |
| `mp verify-artifacts` | `[path]`, `--apk <FILE>`, `--aab <FILE>`, `--so <FILE>`, `--symbols <FILE>`, `--max-bytes <N>`, `--require-abi <ABI>`, `--allow-unsigned`, `--require-signed`, `--expect-feature <NAME>`, `--skip-size-gate`, `--strict`, `--json`, `--verbose` | Cross-OS Android artifact verifier (ELF 16 KB, v1/v2 signature detection, required ABIs, size ceilings, feature gating) |
| `mp verify-device [path]` | `--apk <FILE>`, `--package <ID>`, `--activity <NAME>`, `--serial <ID>`, `--wait-seconds <N>`, `--lock-cycles <N>`, `--skip-install`, `--expect-bridge`, `--test-back`, `--json`, `--verbose` | Cross-OS Android device verifier (ABI pre-check, launch, fatal logcat, lock/unlock smoke, optional `--test-back` lifecycle/foreground/marker check) |
| `mp verify-levels [path]` | `--filter <S>`, `--jobs <N>`, `--json`, `--verbose` | Run a game's built-in deterministic level solver across registered levels |
| `mp gen sfx [path]` | `--preset <csv>`, `--seed <N=42>`, `--out <dir=assets/sfx>`, `--json`, `--verbose` | Generate deterministic 48 kHz PCM16 stereo procedural SFX WAV files (`click`, `pop`, `chime`, `win`, `fail`, `slice`, `impact`, `ping`, `pluck`) |
| `mp sim [path]` | `--ticks <N=600>`, `--seed <N=42>`, `--input <replay.json>`, `--dump-state <file>`, `--dump-targets`, `--expect <hash>`, `--expect-state <file>`, `--date <YYYY-MM-DD>`, `--time <i64>`, `--timings`, `--json`, `--verbose` | Run the deterministic 60 Hz simulation (`--ticks` capped at `MAX_SIM_TICKS = 1,000,000`); `--dump-targets` adds sorted `targets: { widgets, entities }` to `--json` output (omitted when unset); `--expect` exits `3` on hash divergence; `--expect-state` diffs the canonical dump against a previous `--dump-state` file and exits `3` with the first differing path; `--date` pins the observed UTC date (default `2026-01-01`, while Android and the desktop preview use live UTC); `--time` injects Unix seconds and conflicts with `--date`; `--timings` adds wall-clock `elapsed_ms` (breaks byte-identical output between runs, so it is off by default); `--verbose` lifts the 32 KB stdout cap |
| `mp budget [path]` | `--preset custom\|playable\|web\|android`, `--max-bytes <N>`, `--top <N=10>`, `--json`, `--verbose` | Audit shippable project asset sizes by category (`scenes`, `scripts`, `textures`, `audio`, `fonts`, `meshes`, `other`) skipping `.git`, `.mp`, `target`, `dist`, and `node_modules`. Built-in ceilings: `playable` (`5 MiB`), `web` (`15 MiB`), `android` (`25 MiB`). Exits `0` within budget, `3` when over budget, `2` on invalid directory/flags. JSON output is capped at `16 KB` |
| `mp diff <a> <b>` | `--limit <N>`, `--out <PNG>`, `--threshold <0..=255>`, `--max-diff-pct <0.0..=100.0>`, `--json`, `--verbose` | Compare two canonical simulation state JSON dumps or two PNG images (detected by `.png` extension, PNG magic bytes, or PNG flags). In PNG mode, computes `changed_pixels`, `changed_pct`, `max_channel_delta`, and `changed_bbox`, optionally writes a highlighted visual diff PNG with a 1 px cyan bounding box via `--out`, handles mismatched dimensions with `dimension_mismatch: true` (exit `3`), and caps `--json` output at `8 KB` |
| `mp bisect [path]` | `--ticks <N=600>`, `--seed`, `--input`, `--baseline-seed`, `--baseline-input`, `--expect-state <file>`, `--date`, `--json`, `--verbose` | Compare replay prefixes against a good run using the same date; binary-search the first divergence and report its first entity/component/field difference. Baseline seed defaults to the run seed, and baseline input defaults to the run input. `--expect-state` checks the final canonical state without replacing an earlier prefix result; exits `3` on divergence. Default JSON is under 1 KB |
| `mp rewind [path]` | `--at <TICK=0>`, `--window <1..=64=8>`, `--step <K=1>`, `--seed`, `--input`, `--date`, `--watch <ID\|NAME>`, `--snap-out <PNG>`, `--json`, `--verbose` | Scrub a deterministic tick window ending at `--at` with per-tick `state_hash`, `changed`, causal `diff`, `first_change_tick`, and optional PNG capture. JSON output is capped at 16 KB |
| `mp trace [path]` | `--entity <ID\|#ID\|NAME>` (required), `--ticks <N=600\|START..END>`, `--seed`, `--input`, `--date`, `--json`, `--verbose` | Print one entity's components and state hash across inclusive ticks; entity ids and unique names are accepted. Default JSON is under 2 KB; verbose output is capped at 32 KB |
| `mp snap` | `--scene <file\|dir>`, `--shots <spec.json>`, `--tick <N=0>`, `--input <replay.json>`, `--seed <N>` (manifest, then 42), `--date <YYYY-MM-DD>` (manifest, then `2026-01-01`), `--out <png=snap.png>`, `--width`, `--height`, `--matrix`, `--profile <name>`, `--no-build`, `--no-audio`, `--query <expr>` (repeatable), `--ascii`, `--dom`, `--crop <spec>`, `--diff <a> <b>`, `--debug-overlay <bounds\|colliders\|ui\|all>`, `--filmstrip [--count N=8 --step K=6 \| --ticks t0,t1,...]`, `--gif [--delay-ms N=100] [--count N=8 --step K=6 \| --ticks t0,t1,...]`, `--run-init`, `--verbose`, `--json` | Render one frame offscreen to PNG at the scene canvas size (or explicit size; `--tick` capped at `MAX_SIM_TICKS = 1,000,000`). `--debug-overlay` composites crisp color-coded bounds/collider/UI/safe-area outlines without changing `state_hash`. `--gif` encodes a deterministic animated GIF89a with `NETSCAPE2.0` looping (max 32 frames). Single-frame `mp snap` resolves the current directory's project scene when `--scene` is omitted; `--matrix`, `--query`, `--ascii`, `--dom`, `--crop`, `--filmstrip`, and `--gif` require `--scene <file\|dir>`, while `--shots` accepts an optional `--scene`. `--scene <file>` walks up to the project `Cargo.toml`, so a scene file under a compiled game is dispatched to the game binary (174 runtime entities (30 authored) for `examples/m2_arcade/scenes/game.scene.json` at tick 600); `--scene <dir>` resolves the project scene first (`main_scene`, then `scene.json`) and does the same. `--matrix` audits each viewport profile; `--profile desktop` and `--profile mobile` override `[ui] target` in `mindpalace.toml` (`desktop` audits `desktop_16_9` without a banner; `mobile` keeps the existing portrait/landscape profiles), while any other `--profile` value is forwarded as a Cargo profile and is not used as a matrix selector. `--input <replay.json>` is applied before capture/audit, matrix `--json` reports `profile_count`, `violation_count`, and per-profile `profiles`, and `[ui] min_touch_dp` must be finite and non-negative (default `48`). `--shots <spec.json>` renders a batch: the spec carries `out_dir`, optional defaults (`scene`, `preset`, `seed`, `date`, `safe_area`) and a `shots` list whose entries set `name`, optional `scene`/`preset`/`width`/`height`/`seed`/`date`/`input`/`safe_area`, `tick` and `hide_ui`. Built-in Play Console presets are `play-phone-1080x1920`, `play-phone-1080x2340`, `play-tablet-7-1200x1920`, `play-tablet-10-1600x2560` and `play-feature-1024x500`; explicit sizes are capped at 16,384 px. Shot names must be unique and 1-80 characters of `[A-Za-z0-9_-]`, and every resolved path must stay inside the project root. `--json` prints one `{ok, spec, count, shots}` object whose entries carry `name`, `scene`, `out`, `width`, `height`, `tick`, `hide_ui`, `non_background_pixels`, `distinct_colours`, `blank` and `state_hash`; a blank shot sets `ok: false`, adds `exit_code: 1` and exits `1`. `--verbose` keeps the full per-widget `ui` diagnostics instead of the summary and lifts the 32 KB stdout cap. A scene with no manifest of its own inside the engine checkout, or a data-only project, renders locally instead of dispatching |
| `mp schema digest` | `--3d`, `--json`, `--verbose` | Print a compact, name-sorted component/field digest of Scene v1 (or `Scene3d` with `--3d`); `--verbose` lifts the 32 KB stdout cap |
| `mp script check [path]` | `--require`, `--json`, `--verbose` | Run built-in Stage 1 Luau checks and optional/required `luau-analyze` strict typing (honors `MP_REQUIRE_LUAU_ANALYZER=1`; missing analyzer is exit `4` when required or `skipped: true` otherwise) |
| `mp script profile [path]` | `--ticks <N=60>`, `--seed <u64>`, `--date <YYYY-MM-DD>`, `--input <replay.json>`, `--max-instructions <N>`, `--json`, `--verbose` | Deterministically profile Luau per-tick instruction usage vs the watchdog limit (`<= 8,192 B` JSON); exits `3` if peak tick exceeds `--max-instructions` or `2` on invalid `--ticks`/missing script |
| `mp script run <path>` | `--ticks <N=1>`, `--seed <u64=0>`, `--input <replay.json>`, `--logs-max <N>`, `--scene <file>`, `--json`, `--verbose` | Execute a standalone `.luau` file or project entry, apply an optional `--input` replay, drain `mp.log` lines, and report runtime errors (`0` clean, `1` script error, `2` missing). Seed resolves CLI → replay → manifest → `0`; date resolves replay → manifest → deterministic `2026-01-01`. `--logs-max N` keeps the first `N` log lines and reports `total_logs` and `logs_truncated`; non-verbose `--json` stays within 32 KiB. See also `mp sim --until <PREDICATE>`, `mp snap --expect-text <TARGET=EXPECTED>`, `[validation] required_entities` in `mindpalace.toml` (`MISSING_REQUIRED_ENTITY`), and `mp bake atlas --scale <1..=8> --preview-png <path>` |
| `mp serve [path]` | `--session-dir <DIR>` | Run a long-lived JSON-line protocol server over stdio with mandatory `hello` / `protocol_version` handshake, per-session isolated state dir and exclusive `session.lock`, and `ping`/`validate`/`map`/`schema`/`sim`/`playtest`/`scene_patch`/`shutdown` ops |
| `mp preview [path]` | `--overlays <safe-area,collisions,fps,ui>`, `--phone-frame`, `--shader <file.wgsl>`, `--port <N>`, `--lan`, `--bind <IP>` | Interactive `winit` desktop preview at fixed 60 Hz with live scene/shader hot reload; passing `--port`, `--lan`, or `--bind` serves a built web bundle over HTTP (`127.0.0.1` by default, `0.0.0.0` with `--lan` or `--bind 0.0.0.0`). `--bind <IP>` binds an explicit address and conflicts with `--lan`; the server prints the actual bound port (port `0` reports the OS-selected port) and bracketed IPv6 URLs. `F1`–`F4` toggle overlays, `Space` pauses, `Period` steps one tick. Debug overlays draw above the styled UI, `--phone-frame` defaults to portrait insets (`top:48`, `bottom:34`) when the host reports no safe area, presses on the letterbox are ignored, drags clamp to the canvas, minimized windows skip the frame, and `F12` saves a PNG to `screenshots/<label>_<tick>.png` |
| `mp record [path]` | `--out <replay.json>` (required), `--seed`, `--date <YYYY-MM-DD>`, `--phone-frame` | Record gameplay touches in the desktop preview using the `mp sim`/`mp check` replay schema; the file is written on normal preview exit, with deterministic seed/date defaults. `--phone-frame` records the same default portrait insets it previews, so replay reproduces the layout |
| `mp bench` | `--quads <N=2000>` or `--physics`, `--frames <N=600>`, `--json`, `--verbose` | Measure reusable quad-batch build + headless frame times by default; `--json` reports `profile` (`debug` / `release`). Renderer timing gates (`1 ms` batch, `16.6 ms` p95 frame) target `--release` builds, so a debug run reports `timing_gate_applies: false` and a note instead of exit `4`. `--physics` selects an informational CPU-only benchmark instead. |
| `mp doctor [path]` | `--web`, `--timing`, `--record-engine-path <dir>`, `--api-diff`, `--repair-shell`, `--dry-run`, `--force`, `--json`, `--verbose` | Check the Rust toolchain, GPU adapter, and Linux `pkg-config`/ALSA/Wayland/X11 desktop probes (with distro install hints); prefers a sibling `javac` next to the resolved `java` binary over an unrelated `javac` elsewhere on `PATH` (warns on a JRE without `javac` or mismatched `java`/`javac` major versions); `--timing` measures per-probe wall-clock timings (`rustc`, `cargo`, `javac`, `sccache`, `wasm-bindgen`, `luau-analyze`, `adb`) and emits actionable `hints`; `--web` checks WebAssembly web-build prerequisites (`rustc`, `cargo`, `wasm32-unknown-unknown`, `wasm-bindgen-cli`, and optional project preflight); `--record-engine-path` records a fallback checkout. `--api-diff` is read-only and skips GPU/toolchain probing: it resolves `[path]` upward to the project root (default `.`), fingerprints the seven skill-pack files including normalized root agent instructions, and compares the project and engine checkout with this binary. Missing project packs exit `2`; drift exits `4`. `--repair-shell` plans shell repairs (`--dry-run` previews; user edits need `--force`) |
| `mp bake font <ttf\|otf\|json>` | `--out <prefix>`, `--inspect`, `--max-glyphs <N>`, `--max-bytes <N>`, `--size <px=48>`, `--px-range <px=4>`, `--charset <ascii\|literal>`, `--preset <ascii\|latin1\|cyrillic\|arabic-forms>`, `--chars-file <rel>`, `--json`, `--verbose` | Bake a font to `.msdf.rgba` + `.msdf.json` (+ host-only `.msdf.png`) or inspect an existing `.msdf.json`+`.msdf.rgba` pair (`<= 8,192 B` JSON, SHA-256, codepoint range, bounds check); exits `3` on budget overrun or `2` on corrupt/missing input |
| `mp bake atlas <png\|dir\|json>` | `--out <prefix>`, `--inspect`, `--max-sprites <N>`, `--max-bytes <N>`, `--frames <map.json>`, `--padding <px=2>`, `--extrude <px=1>`, `--max-size <px=2048>`, `--pot`, `--no-trim`, `--json`, `--verbose` | Bake one PNG (raw `.rgba` + `.atlas.json`), pack a directory into one trimmed sheet, or inspect an existing `.atlas.json`+`.rgba` pair (`<= 8,192 B` JSON, SHA-256, utilization %, duplicate/OOB rect check); exits `3` on budget overrun or `2` on corrupt/missing input |
| `mp bake mesh <glb\|gltf\|mesh>` | `--out <prefix>`, `--inspect`, `--max-triangles <N>`, `--max-vertices <N>`, `--stats`, `--lods <N=4>`, `--ktx2 <true\|false>`, `--legacy-mpm1`, `--json`, `--verbose` | Bake a glTF 2.0 `.glb`/`.gltf` into binary `MPM2` `.mesh` plus `.mesh.json`, or inspect an existing `.mpm2` binary with `--inspect` (`<= 8,192 B` JSON, SHA-256, bounds, degenerate count); exits `3` on budget overrun or `2` on corrupt/missing input |
| `mp bake spine <json>` | `--out <path>`, `--inspect`, `--max-bones <N>`, `--max-slots <N>`, `--max-bytes <N>`, `--fps <N=60>`, `--scale <F=1>`, `--json`, `--verbose` | Flatten a Spine JSON v3.8/v4.x skeleton into relative-output `.spine.baked.json` tracks or inspect an existing baked file (`<= 8,192 B` JSON, SHA-256, sorted animations, finite transform check); exits `3` on budget overrun or `2` on corrupt/missing input |
| `mp build android [path]` | `--abi arm64-v8a\|x86_64\|all`, `--release`, `--apk` (default), `--aab` (implies `--release`), `--allow-debug-signing`, `--low-memory`, `--gradle-heap <SIZE>`, `--features <csv>`, `--json` | Build APK/AAB through the project-local `android/` Gradle shell; `--low-memory` caps Gradle heap at `1g` and sets `CARGO_BUILD_JOBS=1`; `--gradle-heap <SIZE>` passes `-Dorg.gradle.jvmargs=-Xmx<SIZE>` (`512m..=8g`); release runs the Rust 16 KB alignment gate and `:app:verifyApk` structural ELF checks. A base release APK must include an `arm64-v8a` split below the size ceiling unless `--abi x86_64` exempts it; a base `--aab` assembles the measured companion APK (`size_gate.applied: true`), while feature builds report `size_gate.applied: false`. A release with no configured keystore fails with exit `4` and `error_class: "signing"`; `--allow-debug-signing` passes `-PmpAllowDebugSigning=true` to Gradle for local, non-published artifacts |
| `mp build web [path]` | `--out <dir>`, `--release`, `--debug`, `--single-file`, `--playable [--max-bytes <N>]`, `--portal <none\|itch\|poki\|crazygames\|youtube>`, `--validate-only`, `--json`, `--verbose` | Build or validate an offline WebAssembly bundle (`<project>/dist/web` by default; relative `--out` resolves against cwd): defaults to `[profile.web]` when declared (overridable via `--release` or `--debug`), locked `wasm32-unknown-unknown` build, exact `Cargo.lock`-pinned `wasm-bindgen-cli`, auto-generated `mp_web.json` from `mindpalace.toml` and `scenes/`/`assets/`/`scripts/` (or honors an existing validated `mp_web.json`), `index.html`, and atomic publish. Release and `[profile.web]` builds enforce raw/gzip WASM ceilings fail-closed with exit `3` (`8/3 MiB` scriptless, `10/4 MiB` Luau) and report `raw_bytes`, `gzip_bytes`, `raw_limit`, and `gzip_limit` in `--json`. `--portal` emits portal-specific packaging wrappers (`itch`, `poki`, `crazygames`, `youtube`); `--validate-only` validates an existing staged directory without rebuilding. `--single-file` collapses the staged bundle into one deterministic offline `index.html` with base64 gzip-compressed `.wasm` and a virtual `fetch` shim; native browser `DecompressionStream('gzip')` support is required (missing support or corrupt data shows the boot-error overlay, with no polyfill or network fallback). `--playable` implies `--single-file`, enforces a 5 MiB ceiling (overridable via `--max-bytes`), `0` external URLs, and `0` `wasi_snapshot_preview1` imports. Fails closed on Play SDKs |

Compiled-game runners reject repeated value flags with exit `1`, including
duplicate `--ticks`, `--out` or `--shader` arguments.

Preview reports runtime errors on stderr. Scene construction errors exit `1`,
unreadable shader files exit `2`, and graphics startup failures, including
rejected initial WGSL, exit `4`. A failed shader reload keeps the last good shader.

JSON failures include a nonempty `error` and the process `exit_code`, including
`bench`, `bisect`, `test`, `doctor --api-diff` and `doctor --repair-shell`.
Validation checks flipbook frames against their atlas, UI `image` sprites
and theme colors, `text` size bounds (`(0, 4096]`), font `line_height`,
and atlas frame bounds, caching metadata per pass. The validation library holds up to 256 errors. On overflow
`TOO_MANY_ERRORS` occupies the last slot. `mp validate --json` shows at most
50 errors and marks truncated output. Directory atlas baking rejects paths outside the root and directory
depths above 64, and skips directories already visited.

### CPU physics benchmark

`mp bench --physics` requires Cargo and a **trusted engine checkout**: it runs
the checkout's `mp_physics_2d` example `physics_step` with `--locked` in the
CLI's build profile. Use a release CLI for representative timings. No GPU or
game project is needed. The default renderer benchmark does not look up a
checkout or invoke Cargo.

Each workload has one static floor and enough dynamic circles to reach 50,
100, 200 or 256 total bodies, in that order. After 60 warm-up steps, it times
`--frames` calls to `PhysicsWorld2D::step` at a fixed 1/60 s timestep, excluding
build and setup. Text lists mean milliseconds per step. `--json` returns one
object with `ok`, `profile`, `frames`, `timing_gate_applies: false` and a
`physics_step` array of `{bodies, frames, avg_step_ms}` rows. Neither profile
has a physics timing gate. Zero frames exit `1`; missing tools, checkout or
helper, a failed run or invalid helper output exit `4`.

### M11.4 input and build options

`mp snap --scene <file|dir> --query "<target> <predicate>"` accepts whitespace-separated
tokens (no quoting syntax inside the expression). Targets are exact widget or drawable entity names without whitespace. Unnamed drawable entities use their stable live `#id` (for example, `#42`); named entities do not receive an additional `#id` alias. Unary predicates
are `visible`, `hidden`, and `inside_canvas`. Binary expressions use
`<a> <operator> <b>` with `above`, `below`, `left_of`, `right_of`, `inside`,
`overlaps`, `disjoint`, `aligned_x`, `aligned_y`, or `min_gap:N`; `N` is a finite,
non-negative canvas-pixel threshold. Repeat `--query` for multiple assertions.
All passing assertions exit `0`; false assertions, malformed expressions,
unknown predicates, invalid thresholds, and unknown targets exit `1` with the
normal JSON envelope when `--json` is requested.

Replay hover events update pointer position without creating touches:
`{"events":[{"tick":3,"phase":"hover","x":24.5,"y":18.0}]}`.
An event may also specify optional `timestamp_us`; hover is not a down/up event
and does not synthesize a touch.

`mp sim --time <i64>` injects Unix seconds (negative values accepted) and
conflicts with `--date`. `mp record` captures UI and gameplay raw touches plus
seed/date and optional safe-area insets; headless replay updates layout each tick,
rebuilds UI on scene changes and routes UI touches before gameplay. It drains
queued storage operations into MemoryStorage after each step.

`mp doctor PATH` requires `--api-diff` or `--repair-shell`. Shell repair plans
all changes first, reports changed paths, and preserves the Gradle namespace,
keystore and icons. Per-file FNV fingerprints in `android/.mp-shell.json` let
unmodified files upgrade across shell versions. Reports separate `upgraded` and
`user_modified` paths; `--dry-run` previews changes, and user edits require
`--force` before replacement. A blocked repair writes no files.
Malformed `android/.mp-shell.json` produces a stderr warning and is treated as an
empty fingerprint map. Differing managed files remain protected as user edits;
use `--force` or delete the fingerprint file to recover.

`mp scene set|patch --allow-invalid` permits invalid output and reports
`written_invalid: true` with a stderr warning naming the target path.
`--dry-run` still writes nothing.

`mp build android --abi arm64-v8a|x86_64|all` selects APK ABIs for debug and
release through `-PmpAbis`; `--aab` requires `all`. Manifest, scene and assets
are validated before Gradle starts. Scene validation checks the configured
`[project].main_scene` (or its default) and recursively checks `.scene.json` files
under its parent directory, plus the project `scenes/` directory if distinct.
It skips `target`, `android`, `.git`, `build`, `.gradle` and `node_modules`
subdirectories. Single-frame `mp snap` defaults to the current project scene when `--scene` is omitted; sub-modes like `--matrix`/`--query`/`--ascii`/`--dom`/`--crop`/`--filmstrip`/`--gif` require `--scene <file|dir>`.

`mp bisect` stores hashes while scanning and reruns the first divergent tick
for component differences. Bounded JSON retains tick/hash/count scalars and
sets `truncated` only when entries were omitted. Hash-only divergence includes
a note. `mp trace` marks missing entities with `absent: true` and trims its oldest
samples first to preserve the tail. Snap UI diagnostics report non-zero
`dropped_gesture_count`.

Pack v33 identity is `e358374612ad2af9`. Its identity hashes seven path/body
entries in fixed order: the skill routing file, then references `rust-api.md`,
`scene-and-ui.md`, `audio-and-fx.md`, `play-services.md`, `android-release.md`,
and the generated root instructions. Bodies normalize CRLF/CR to LF and zero
the embedded digest header; generated project name and snapshot schema URL
substitutions are canonicalized for comparison. Legacy v22 recognition requires
both version `22` and digest `2529117f38b85996`; its version header alone is
insufficient. Use `mp doctor --api-diff --json` to inspect compatibility.

Raw `mp schema digest` is locked at 2,047 bytes (ceiling 2,048 bytes), SHA-256
`2d468808be3907b6dbe1922900f10dea5a5e6778366f1d5f484c22188ee3dbf0` (`mp schema digest --3d` is 569 bytes, ceiling 1,024 bytes).

Rust scaffolds use relative engine dependency paths; `--engine-path` selects
the checkout and `PlayerHost::new_with_plugin` loads the plugin.

### Templates

| Template | Contents | Android build |
|---|---|---|
| `empty` (default) | Starter scene with a card, a draggable orb and a `player` circle | Data-only: `mp build android` compiles the workspace `mp_player` crate and packages `scenes/`, `assets/` and `mp_host.json` |
| `2d-arcade` | Same project layout; the starter scene is the `04f1d8d81584f121` baseline | Data-only, as above |
| `rust` | Standalone Cargo project (`cdylib` + host binary) with relative engine dependency paths (or standalone `crates.io` deps outside an engine checkout), `rust-version = "1.96.0"`, an empty `[workspace]` and a copied 16 KB `.cargo/config.toml` | Compiled: its own directory is the Gradle `mpRepoRoot` and the project package is built |
| `luau` | Compiled scaffold with `scripts/main.luau`, `[features] scripting = true` and a core plugin registering `ScriptPlugin` | Compiled as above; the plugin embeds the entry source, so rebuild to ship edits |
| `3d` | Standalone hybrid 3D `RenderStage` starter with `wasm32` `start_3d` entrypoint | Compiled as above with `mp_render_3d` linked |
| `slice` | Playable vertical-slice starter passing `mp snap --matrix` and day-1 `mp verify` (versioned save, rewarded ad hook, matrix-safe HUD, `wasm32` `start_2d`) | Compiled as above |

`mp_host.json` selects the scene and seed the player runs:

```json
{ "scene": "scenes/main.scene.json", "seed": 42 }
```

### Checking Luau

Run `mp check <project> --json` with the project directory. When scripting is enabled,
the first stage checks regular `scripts/**/*.luau` files without following
symlinks. Stage 1 checks the `--!strict` header, syntax, forbidden APIs and
literal import paths without executing scripts. It is **not** a type checker.

For type diagnostics put the official `luau-analyze` (0.751) on `PATH`.
`mp doctor --json` reports availability, not version compatibility. A failed
`--help` probe yields `luau_analyze: "not_installed"`; Stage 1 still runs.
After a successful probe, analyzer failures fail the script stage (exit `1`).
Inspect `files_checked`, `diagnostic_count`, `diagnostics` (first eight, or
`--verbose` for all) and `luau_analyze` (`ok`, `diagnostics`, `error` or
`not_installed`). Type errors use `MP_SCRIPT_TYPE` and original file/line locations.

Strict analysis uses temporary copies with a typed local `mp` and rewrites
common literal script-root imports such as `require("lib/clock")` for the analyzer.
It neither edits game files nor installs a runtime stub or module loader.
`mp capabilities --json` describes CLI commands. For flat `mp.*` functions and
host requirements see `references/rust-api.md` in the pack and the
[game development guide](GAME_DEV_GUIDE.md).

### Examples

With matching inputs, ticks and seed, host and Android `state_hash` values
agree for scenes that do not read live UTC. If a scene calls `utc_date()` or
`daily_seed()`, pass the device run's UTC date with `mp sim --date YYYY-MM-DD`.

```powershell
mp new my-game --name "My Game" --template 2d-arcade
mp new my-game-rs --name "My Game" --template rust
mp new my-game-luau --name "My Game" --template luau
mp check my-game-luau --json
mp validate examples/m2_arcade --json
mp map examples/m2_arcade --json
mp test examples/m2_arcade --json
mp check examples/m2_arcade --skip-snap --json
mp scene set examples/m2_arcade/scenes/game.scene.json player.Transform.x 42 --dry-run --json
mp doctor my-game --api-diff --json
mp sim examples/m2_arcade --ticks 600 --seed 42 --input examples/m2_arcade/test-input.json --expect ed1947465865795a --json
mp sim my-game --ticks 600 --seed 42 --dump-state state.json
mp sim my-game --ticks 600 --seed 42 --date 2026-03-15
mp record my-game --out input.json --seed 42 --date 2026-03-15
mp sim my-game --input input.json --dump-state replay-state.json
mp bisect my-game --ticks 600 --input changed.json --baseline-input good.json --json
mp trace my-game --entity player --ticks 100..140 --json
mp diff before.json after.json --json
mp schema digest --json
mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600 --seed 42 --out frame.png --width 1080 --height 2400 --json
mp snap --shots store-shots.json --scene examples/m2_arcade --json
mp preview examples/m2_arcade --phone-frame   # F12 saves screenshots/preview_<tick>.png
mp preview examples/m2_arcade --overlays safe-area,collisions,fps,ui
mp bench --quads 2000 --frames 600 --json
mp --engine-path . bench --physics --frames 1000 --json
mp bake font Silkscreen-Regular.ttf --out assets/fonts/silkscreen --size 48 --px-range 4
mp bake atlas art.png --out assets/textures/ui --frames frames.json
mp bake atlas assets/sprites --out assets/textures/ui --max-size 2048 --pot
mp bake atlas assets/sprites --out assets/textures/untrimmed --no-trim
mp build android --release --apk examples/m2_arcade
mp build android --release --aab --json examples/m2_arcade
mp doctor --web examples/m2_arcade --json
mp build web --release --json examples/m2_arcade
mp build web --release --json examples/m4_hybrid_3d
mp preview examples/m2_arcade --port 8080
```

## `--json` contract

With `--json`, stdout is **pure JSON** (single object, no log lines) for every
exit code `0`-`5`, including argument-parsing errors: a command that already
printed a richer object marks its error as reported, so `main` never appends a
second envelope. For
`mp build android --json`, Gradle output is captured quietly to a per-build log
file (nothing forwarded on success); Gradle is always invoked with
`--no-daemon` (on Windows the daemon otherwise inherits the caller's
stdout/stderr handles and the pipe never closes). Exit-`4` build reports
classify the failure with `error_class`:

| Value | Meaning |
|---|---|
| `toolchain` | The Gradle shell, build tools or engine workspace are missing or could not be launched. |
| `signing` | No release signing key was configured. |
| `gradle` | Gradle ran and returned a failure. |
| `size_gate` | The required base `arm64-v8a` APK is missing or reaches the size ceiling. |
| `alignment_gate` | Structured `:app:verifyApk` APK/ELF structural failures, or the Rust 16 KB gate finding unaligned `LOAD` segments with `llvm-readelf` or a failed `zipalign -c -P 16 4` check. |

`:app:verifyApk` is the Gradle structural ELF-completeness task: it rejects
corrupt ELF headers, truncated section headers, out-of-bounds `PT_LOAD`
segments, exact 1 MiB truncations, and missing `.so` entries under `lib/`.
Only structured `:app:verifyApk` diagnostics map to `error_class:
"alignment_gate"`; unrelated Gradle failures stay `gradle`. Separately, the
CLI's Rust 16 KB alignment gate checks generated `.so` `LOAD` alignment with
`llvm-readelf` and runs `zipalign -c -P 16 4` on APKs. Its unaligned or missing
`LOAD` segments, a failed `zipalign -c -P 16 4` check or missing `zipalign`, and
a failure to launch `llvm-readelf` report `alignment_gate`; other 16 KB gate
failures, such as a failed `llvm-readelf` run, a missing `llvm-readelf`, or a
`zipalign` launch failure, report `toolchain`.

For a Gradle failure, read `error_excerpt` first (at most 20 lines), then
`log_path` for the full output. The excerpt strips ANSI colour, `\r` progress
rewrites and control characters. A preflight rejection has no Gradle log;
size and alignment failures carry gate diagnostics. Success reports include `apk_path`,
`aab_path` / `aab_bytes`, `symbols_path` / `symbols_bytes` and
`version_code` / `version_name`; `release_signing` says whether the release
keystore or the debug fallback signed the build.

Once a build reaches packaging, the CLI clears previous outputs for the
requested variant before invoking Gradle. A failed build therefore removes
the previous artifacts for that variant; inspect the failure report before
using any outputs. A build waiting for another CLI build prints one notice on
stderr; JSON stdout stays parseable.

`mp validate --json` errors carry a `hint` (valid fields, enum values,
ranges) so scenes fix in one turn without the schema file; the error list
is capped at 50 with `"truncated": true` when capped.

Agent reports stay small by default. `mp snap --json` summarises its `ui` block
(`widget_count`, `problem_count`, the first few problems and warnings) unless
`--verbose` is passed, and the 32 KB stdout budget only lifts in verbose mode.
That flag exists on every budgeted command: `mp new`, `mp snap`, `mp validate`,
`mp test`, `mp check`, `mp map`, `mp scene set`, `mp scene patch`, `mp sim`,
`mp bisect`, `mp trace`, `mp diff`, `mp record`, `mp bench`, `mp doctor`, `mp schema digest`, `mp bake atlas`
and `mp bake font`. Both bakers support `--json`, including failure reports. When a
payload is over the cap, the `payload_truncated` envelope names the escape
hatch.
The budget is measured on the pretty-printed bytes `mp` prints. An over-cap
payload keeps or drops each top-level container whole (measured, never
estimated) before it caps scalars, so a kept array is never half-written; it
then adds
`"payload_truncated": true`, `"omitted_bytes"` and a `hint`; an oversized
scalar string is shortened until it fits. Re-run with `--verbose` for the whole
payload. `mp snap` compares rendered pixels against `clear_color` (±1 sRGB unit)
so uniform non-clear frames pass (`exit 0`), while clear-only frames still write
`--out` as evidence and exit `1`.
If a compiled game's 3D depth target fails, `mp snap` (including `--shots`)
exits `4` before reading back or writing the affected frame. `--json` emits
one `{"ok":false,"exit_code":4,"error":"3D depth target failed","depth_failed":true}`
object. Pending depth validation alone is not a failure.
`mp diff` reports the first `--limit` divergent fields (`"truncated": true` when
capped) rather than both whole files, and `mp schema digest` renders a few
hundred bytes of component/field names instead of the full JSON schema.
When snapshots differ, the single `mp diff --json` object includes `ok: false`
and `exit_code: 3`, with `error: "canonical state dumps differ"`.

Engine resolution for standalone installs (`mp doctor`, `mp build android`,
`mp bench --physics`, Rust scaffolds): `--engine-path <dir>` → `MINDPALACE_HOME` → recorded root →
the checkout used to compile the CLI. The marker is `crates/mp_player/Cargo.toml`.
Record a checkout with `mp doctor --record-engine-path <dir>`.

### Web builds (`mp build web` and `mp doctor --web`)

`mp build web --json` emits a single success object with `ok: true`,
`exit_code: 0`, `command: "build web"`, `mode: "web"`, `release`, `out_dir`,
`wasm_bytes`, `cargo_wasm_bytes`, `assets`, `bundle_bytes`, `bundle_file_count`,
and `wasm_bindgen_version` (plus `single_file_bytes` when `--single-file` or
`--playable` is used, and `playable`, `playable_max_bytes`, and
`playable_headroom_bytes` when `--playable` is used). `mp doctor --web [path] --json` reports `ok`,
`exit_code`, `command: "doctor"`, `mode: "web"`, `rustc`, `cargo`,
`wasm_target`, `wasm_bindgen`, `project`, and `warnings` (adding `error`,
`error_class`, and `hint` on failure). `--web` cannot be combined with
`--record-engine-path`, `--api-diff`, `--repair-shell`, `--dry-run`, or
`--force`.

Failures emit `ok: false`, `exit_code`, `command`, `mode: "web"`, `error`,
`error_class`, `hint`, and an optional bounded `error_excerpt` (at most 20
sanitized lines):

| Exit | `error_class` | Meaning |
|---:|---|---|
| `0` | — | Success |
| `1` | `usage`, `project`, `paths` | Invalid flags, manifest/`Cargo.toml`/`cdylib`/`Cargo.lock`/scene errors, enabled `ads`/`billing`/`play_games`, `ads.levelplay.adapters`, `scripting.entry`/`.lua`/`.luau` scripts when `features.scripting = false`, missing/invalid `scripting.entry` or Stage 1 script errors when `features.scripting = true`, root/ancestor/symlink/non-dir `--out`, or reserved bundle filename collisions |
| `2` | `assets` | Symlinks, invalid bundle paths, special files, `> 1024` assets, or path + payload bytes over the bundle cap |
| `3` | `validation`, `budget` | `--validate-only` bundle errors or `--playable` byte-ceiling overruns |
| `4` | `toolchain`, `cargo`, `artifact`, `bindgen`, `publish` | Missing `rustc`/`cargo`/`wasm32-unknown-unknown`/`wasm-bindgen-cli` (or `wasi-sdk` when `features.scripting = true`), Cargo build error, wrong cdylib artifact selection, `wasm-bindgen-cli` version mismatch vs `Cargo.lock` or bindgen failure, or publish error |

Serve built bundles over local loopback HTTP (never `file://`):

```sh
mp preview <project> --port 8080
mp preview <project> --bind 127.0.0.1 --port 8080
```

`--bind <IP>` activates the HTTP preview on an explicit address and conflicts
with `--lan`; without `--bind`, `--port`, or `--lan` the interactive desktop
preview runs instead. The server binds loopback `127.0.0.1` by default (`0.0.0.0`
with `--lan` or `--bind 0.0.0.0`), prints the actual bound port (port `0` reports
the OS-selected port), and formats IPv6 URLs with brackets such as
`http://[::1]:8080/`. The server re-resolves the bundle root per request so
atomic file overwrites and directory swaps serve updated assets immediately,
emits `Cache-Control: no-store, no-cache, must-revalidate` and
`Pragma: no-cache` without `ETag`/`304`, and enforces canonical path containment
against traversal and escaping symlinks.

Then open `http://127.0.0.1:8080/` in a WebGPU- or WebGL2-capable browser. Both
`examples/m2_arcade` (2D) and `examples/m4_hybrid_3d` (hybrid 3D + 2D HUD)
produce scriptless offline bundles; projects with `features.scripting = true`
produce scripted bundles via `wasi-sdk` 34+.

### `mp snap` UI diagnostics (text-first)

When the scene declares an authored `ui` tree, `mp snap --json` additionally
renders the styled-UI layers into the PNG and includes a compact `ui` block:

- `ui.widgets[]` - one row per widget: `widget` (positional layout index,
  `0..n` in tree order — **not** a stable id, so inserting a widget renumbers
  every later row), `kind` (`stack`, `text`, `button`, `toggle`, `slider`,
  `scroll`, `image`, `modal`), laid-out `rect`
  (`[x, y, width, height]`, scroll offset applied), and the boolean flags
  `truncated` (label ellipsized or height-capped), `overflowed` (label still
  wider than its box at minimum scale) and `out_of_bounds` (rect outside the
  canvas).
- `ui.warnings[]` — human-readable strings for the same problems (capped),
  plus `text metrics unavailable: no font resolved` when the scene labels
  widgets but no font is available, and `widget cap (256) exceeded: N widget(s)
  dropped` when the authored tree declares more than `MAX_WIDGETS = 256`
  widgets (alongside `256` named nodes, `128` Text entries, and `256` queued
  mutations; the fixed table drops the extras instead of allocating).
- `ui.widget_count`, `ui.problem_count` and `ui.unmeasured_labels` are numbers
  an agent can branch on: `unmeasured_labels` counts labelled widgets with no
  font, so a non-zero value means `problem_count` is a lower bound.
- `ui.dropped_widgets`, `ui.dropped_events` and `ui.truncated_labels` appear
  only when nonzero. Authored labels keep at most 96 bytes of valid UTF-8.


Agents can therefore detect clipped labels and off-screen widgets from one
cheap text call instead of inspecting screenshots. Scenes without `ui` omit
the key entirely, so existing consumers are unaffected.

Example (abridged):

```json
{
  "ok": true,
  "ui": {
    "widget_count": 1,
    "problem_count": 1,
    "unmeasured_labels": 0,
    "widgets": [
      { "widget": 0, "kind": "button", "rect": [24, 92, 220, 72],
        "truncated": true, "overflowed": true, "out_of_bounds": false }
    ],
    "warnings": ["widget 0 (button) label truncated"]
  }
}
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Validation / usage error (bad schema, unknown flags, manifest conflict) |
| `2` | Asset / IO error (missing scene file or unreadable IO; a missing referenced atlas/font is a validation error, exit `1`) |
| `3` | Divergence or failed verification/budget/bundle/asset gate (`mp sim --expect` hash mismatch, `mp diff` differing snapshots, `mp verify`, `mp budget`, `mp playtest` lost/stuck, or over-budget `mp script profile`) |
| `4` | Toolchain / GPU failure, the base-release APK ceiling (`< 5,000,000 B (~4.77 MiB)` required), a release build without a release keystore, or a forwarded child process that failed outside `0`-`5` |
| `5` | Scene revision conflict (`REV_MISMATCH`), including stale `--expect-rev` and refused `mp scene undo` overwrites |

Commands that run a compiled game binary (`mp sim`, `mp snap` and `mp preview`
delegate to the project's own `mp_runner` via `cargo run`) fold the child's
exit status into the table above: cargo reports its own build failures as
`101` and a signal-terminated child has no code at all, so both become `4`.
Under `--json` those runs still emit exactly one object.

## `mindpalace.toml` schema

Unknown sections and unknown keys within a section are validation errors (exit `1`).

```toml
[project]
name = "My Game"            # optional; defaults to the directory name
main_scene = "scenes/main.scene.json"   # optional

[game]
id = "com.example.mygame"   # Android applicationId
name = "My Game"
version = "0.1.0"
orientation = "portrait"    # portrait | landscape | sensor

[features]
ads = false                 # requires ad_provider when true
ad_provider = "admob"       # "admob" XOR "levelplay"
billing = false             # Play Billing
play_games = false          # Play Games Services v2
scripting = false           # opt-in sandboxed Luau scripting
audio = true                # deprecated (accepted & ignored with warning)
complex_text = false        # deprecated (accepted & ignored with warning)

[scripting]                 # required when features.scripting = true
entry = "scripts/main.luau"

[ads.levelplay]             # optional LevelPlay mediation adapters
adapters = ["unityads"]

[android]
min_sdk = 27                # >= 27 (cargo-ndk builds the native libs for it)
target_sdk = 36             # >= min_sdk
locales = ["en"]            # resource locales to keep; [] keeps all locales
version_code = 1
version_name = "0.1.0"
app_name = "My Game"                    # optional launcher label override
orientation = "portrait"                # optional override: portrait | landscape | sensor
icon_foreground = "assets/icon_fg.png"  # optional adaptive-icon foreground PNG
icon_background = "#1B1E28"             # optional #RRGGBB or background PNG path
admob_app_id = "ca-app-pub-1234567890123456~1234567890"  # required by monetization-admob
levelplay_app_key = "0123456789abcdef"  # required by monetization-levelplay
play_games_app_id = "123456789012"      # required by play-games (6-20 digits)

[window]                    # preview logical size (present-table defaults)
width = 1080
height = 2400

[sim]                       # default seed and UTC date for sim and snap
default_seed = 42
default_date = "2026-01-01"

[ui]                        # viewport matrix audit policy
target = "mobile"           # mobile | desktop (desktop audits desktop_16_9 without banners)
min_touch_dp = 48           # finite and non-negative; default 48
```

Invalid `[ui].target` (anything other than `mobile` or `desktop`) or a
non-finite/negative `[ui].min_touch_dp` is rejected with exit `1` by
`mp snap --matrix` and compiled-runner matrix audits.
`min_sdk` below `27`, `target_sdk` below `min_sdk`, or `version_code == 0` are
rejected with exit `1` before Gradle starts. The NDK platform passed to
`cargo-ndk` is `min_sdk` (`-PmpNdkPlatform`), so one value sets both the
manifest floor and the native build target.

`[android].orientation` (when set) wins over `[game].orientation`.
`mp build android` forwards `locales` as `-PmpLocales` (comma-separated).
Direct Gradle builds default to `en`; `-PmpLocales=` keeps all resource locales.
Mixed Debug/Release task lists require `-PmpRelease=true` or `false`; otherwise
run each variant separately. Local release dry-runs still require signing
configuration or the explicit `-PmpAllowDebugSigning=true` opt-in.
Icon fields are synced by `mp build android`; unconfigured projects ship a
default adaptive icon from the template.

Each optional SDK id is required by the feature that reads it: a missing or
malformed `admob_app_id` / `levelplay_app_key` / `play_games_app_id` fails the
build (exit `1`) instead of falling back to Google's sample ids, which only
show test ads and cannot sign in.

`[features]` maps to the fixed Cargo feature list (`monetization-admob`,
`monetization-levelplay`, `billing-googleplay`, `play-games`); the two ad
providers are mutually exclusive and rejected with exit code `1` if both are
enabled. `mp build android --features` overrides the manifest for one build.

## Wave 6–13 Flags & Headless CLI Build

- `mp new --orientation <portrait|landscape> --canvas <WxH>` — set `[game].orientation` and initial `scenes/main.scene.json` canvas dimensions (`64..=8192` per side) at scaffold time.
- `mp snap --input <replay.json> --no-build` — replay an input script before capturing and reuse a prebuilt compiled runner binary.
- `mp sim --no-build --visible-only` — reuse a prebuilt runner binary and omit hidden entities from state dumps.
- `mp build web --package <name> --no-shell --wasm-only` — target a specific workspace package, omit generated HTML shell assets, or emit only the `.wasm` artifact.
- `mp check --skip-matrix` — skip the viewport matrix audit when running targeted local checks.
- `mp bake atlas --filter <glob>` — filter source PNG inputs when baking an atlas.
- `.mpbudgetignore` — list project-relative asset paths excluded from `mp budget` audits.
- `mindpalace-cli --no-default-features` — build a headless ALSA-free CLI binary for Linux CI/container environments.

## Wave 16 Web & Headless Host Additions

- `mp build web --compress-assets` / `[web] compress_assets = true` — opt-in lossless `.rgba.gz` compression during multi-file web staging with transparent `DecompressionStream("gzip")` inflation in `mp_web`.
- `mp build web` now reports `wasm_initial_memory_bytes` / `wasm_max_memory_bytes` (warning above `64 MiB` initial memory) and emits `UNBUNDLED_SCENE` warnings for `.scene.json` / `.scene3d.json` files omitted from the bundle.
- `mp check --no-audio` — pass `--no-default-features` to host `cargo clippy` and `cargo test` for ALSA-free Linux CI.
- `mindpalace-desktop --no-default-features` and `mindpalace-runner --no-default-features` — disable the default-on `desktop-cpal` feature for ALSA-free headless Linux builds.

## Wave 17 Diagnostics & Overlay Additions

- `mp playtest --non-spatial` — skips spatial entity tracking (`tracked_entity: null`), evaluates progress via `playtest_progress()` or by comparing entities, `script_state`, and resources while ignoring clock fields and raw `state_hash`, and reports `stuck_kind: "no_progress"` for stationary UI/card games.
- `mp rewind --diff <TICK_A> <TICK_B>` — emit a compact entity/input diff between two explicit ticks within the 16 KB JSON ceiling; `--window 1 --at 0` cleanly includes tick `0`.
- `mp snap --debug-overlay <layers>` — adds `grid`, `ids`, `pivots`, and `margins` alongside `bounds`, `colliders`, `ui`, and `all`.

## Wave 18 Portal Preflight & Durability

- `mp build web --portal <itch|poki|crazygames|youtube>` — adds fail-closed `MAX_PORTAL_FILES = 1500` and per-portal bundle size caps (`YouTube`: `15 MiB` / `15,728,640 B`, `Poki`/`CrazyGames`: `20,000,000 B`, `itch`: `500,000,000 B`).
- `mp scene` atomic undo sidecars now `fsync` the parent directory on Unix after rename.

## Error codes

Run `mp explain <code>` (or `mp explain <code> --json`) to inspect any CLI exit code (`0`–`5`) or machine-readable error code (`ID_TOO_LARGE`, `FLAG_INJECTION`, `PATH_ESCAPE`, `INVALID_HELLO`, `PROTOCOL_VERSION_MISMATCH`, `UNKNOWN_OP`, `BUDGET_EXCEEDED`, `UNKNOWN_EXPLAIN_CODE`, `GRAPH_*`, and scene validation codes) without changing `mp capabilities --json`.

