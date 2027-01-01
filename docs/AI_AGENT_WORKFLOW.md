# AI Agent Workflow

MindPalace is built so an AI coding agent can generate, verify and ship a game
without ever opening a window. Scenes are plain JSON with
`deny_unknown_fields`, so schema bugs surface as exit code `1` with a
structured report, not runtime surprises.

## The headless verification loop

Start with `mp capabilities --json` for CLI commands and `mp help search "<phrase>" --json`
for task routing. Pack v33 (`e358374612ad2af9`) routes Rust and Luau to
`.agents/skills/mindpalace/references/rust-api.md`. The CLI manifest is not a
list of Luau `mp.*` functions. For HUD targets and audio limits follow the links
to `scene-and-ui.md` and `audio-and-fx.md`.

For scene edits, pass the latest revision with `--expect-rev` (exit `5` on
conflict). Re-read before retrying; `mp scene undo` reverts one edit. Use
`mp verify-levels` for puzzle checks and `mp snap --shots` for batch captures.

For animation frames with a shared origin, bake the directory with
`mp bake atlas sprites --out assets/actors --no-trim --json` to retain
transparent borders. If validation reports `BAD_TEXTURE_DIMENSIONS`, check
the declared dimensions and RGBA byte count before retrying.

```powershell
# 1. Scaffold or edit scenes (JSON only). For surgical edits prefer the
#    validated, atomic scene commands (dry-run first; bytes are preserved on
#    failure, dry-run and no-op). Index the project without scanning it:
mp new my-game --name "My Game" --template 2d-arcade
mp map my-game --json
#    For cross-file edits, build and query the project knowledge graph:
#    mp graph build my-game --json && mp graph query my-game --op find|callers|blast|snippet --symbol <sym> --json
mp scene set my-game/scenes/main.scene.json player.Transform.x 42 --dry-run --json
mp scene patch my-game/scenes/main.scene.json '[{"op":"test","path":"/name","value":"My Game"}]' --dry-run --json

# 2. The composite gate (script if enabled, fmt/clippy/test for Cargo projects, then
#    validate/sim/snap) preserves the first failure.
mp check my-game --json
# For a compiled rust or luau project, mp test <project> --json runs Cargo tests.

# 3. Deterministic replay with a hash assertion (exit 3 on divergence)
mp sim my-game --ticks 600 --seed 42 --expect 04f1d8d81584f121 --json
#    --date YYYY-MM-DD pins the observed UTC date; headless sims default to
#    2026-01-01 while devices use live UTC, so daily-seed logic stays testable.
mp sim my-game --ticks 600 --seed 42 --date 2026-03-15 --json

# 4. Frame capture: render one headless PNG (exit 4 on GPU issues), with
#    text-first UI diagnostics in the same --json report
mp snap --scene my-game/scenes/main.scene.json --tick 600 --seed 42 --out frame.png --json

# 5. Compare two dumped states (exit 3 when they differ)
mp sim my-game --ticks 600 --dump-state before.json
mp diff before.json after.json --json

# 6. Ship: build the Android APK with all gates (exit 4 on size/16 KB breach)
mp build android --release --apk --json my-game
```

Every command prints pure JSON on stdout with `--json` — exactly one object for
every exit code `0`-`5`, so an agent can `json.loads` the result directly. Build
failures stay compact:
`{ok:false, error_class, log_path, error_excerpt}` (≤20 root-cause lines, ANSI
codes stripped) instead of a
wall of Gradle output; validation errors carry a `hint` with valid fields /
enum values, capped at 50. When `mp sim`/`mp snap` delegate to a compiled game
binary, cargo's own `101` and a killed child become exit `4` — the documented
range never leaks cargo's conventions.

Agent reports are summary-first to save context: `mp snap --json` reports a
`ui` summary (`widget_count`, `problem_count`, the first few problems and
warnings) unless `--verbose` is passed, which also lifts the 32 KB stdout cap;
`mp diff` reports the first diverging fields (`--limit`); and `mp schema digest`
prints a few hundred bytes of component/field names instead of the whole JSON
schema. `mp map --json` stays under 2 KB by default (exact omission counts;
`--verbose` lists everything) and `mp test --json` returns structured diagnostics
for `--template rust` and `--template luau` instead of raw Cargo output.
Use `--verbose` to lift the cap on
`mp new`, `mp validate`, `mp test`, `mp check`, `mp map`, `mp scene set`,
`mp scene patch`, `mp sim`, `mp snap`, `mp diff`, `mp bench`, `mp doctor`,
`mp schema digest`, `mp bake atlas`, and `mp bake font`. Check skill-pack
drift without GPU/toolchain probing with `mp doctor --api-diff --json`. Both bakers accept `--json`; font reports include missing
glyphs in the `missing` array.
When the cap does apply, the envelope says `"payload_truncated": true` with
`"omitted_bytes"` greater than zero; the empty-truncation case is never emitted.

The authored UI is fixed-capacity: a screen may declare at most
`MAX_WIDGETS = 256` widgets (`256` named nodes, `128` Text entries, `256`
queued mutations), and extras are dropped (no heap growth).
`mp snap --json` warns `widget cap (256) exceeded: N widget(s) dropped` and
`text metrics unavailable: no font resolved` when a labelled screen has no font,
so a broken screen never reports a silent all-clear.

Additional v0.18–v0.20 agent commands (all bounded, deterministic JSON):
- `mp rewind [path] --at <T> --window <N> --step <K> [--watch <ID|NAME>] [--snap-out <PNG>] --json` — tick-window scrubber with causal diffs (`<= 16 KB`).
- `mp diff <a.png> <b.png> [--out <diff.png>] [--threshold <0..=255>] [--max-diff-pct <F>] --json` — pure-Rust visual PNG comparator and diff image generator (`<= 8 KB`).
- `mp budget [path] --preset playable|web|android|custom [--max-bytes <N>] --json` — shippable asset-size ceiling auditor (`<= 16 KB`).
- `mp scene stats [path] [--strict-assets] --json` — entity/component/UI `256`/`128` headroom and asset-reference auditor (`<= 8 KB`).
- `mp script profile [path] [--ticks <N>] [--max-instructions <N>] --json` — deterministic Luau per-tick instruction-budget profiler (`<= 8 KB`).
- `mp bake <mesh|font|atlas|spine> <file> --inspect [--max-*] --json` — pure-Rust binary asset inspection with SHA-256 and budget gates (`<= 8 KB`).
- `mp mcp [path] [--tools] [--read-only] [--mode open|cautious|strict]` — lean 13-tool JSON-RPC 2.0 MCP facade (`<= 8,192 B` tool definitions, including read-only `mp_graph`).

Standalone installs (outside the engine checkout) work directly from `crates.io`
via `scripts/install.sh` / `scripts/install.ps1` / `cargo install mindpalace-cli --locked`
and scaffold standalone `crates.io` projects automatically. When using a local
engine checkout, resolution order is:
`--engine-path` → `MINDPALACE_HOME` → recorded root → validated compile-time
checkout. `mp doctor --record-engine-path <checkout>` sets the default for
future Rust scaffolds, including their Cargo dependencies and Android linker config.

For `--template rust` games, one import brings in everything (math, ECS,
runtime, UI, audio, storage, platform types):

```rust
use mp_runtime::prelude::*;
```

UI iteration is text-first: `mp snap --json` reports per-widget rects plus
`truncated` / `overflowed` / `out_of_bounds` flags and warnings when the
scene declares a `ui` tree, so clipped labels are caught from the JSON
alone — only open the PNG when the text says the layout is clean.

Reference hashes (verified 2026-12-12):

| Project | Command | `state_hash` |
|---|---|---|
| fresh `2d-arcade` scaffold | `mp sim --ticks 600 --seed 42` | `04f1d8d81584f121` |
| Star Sweeper (`examples/m2_arcade`) | `mp sim --ticks 600 --seed 42 --input test-input.json` | `ed1947465865795a` |

## Exit-code contract for CI / agents

| Code | Meaning | Agent action |
|---|---|---|
| `0` | success | continue |
| `1` | validation / usage error | fix the scene JSON or flags (report is in `--json` output) |
| `2` | asset / IO error (missing scene file or unreadable IO) | fix the input file or IO permissions; a missing referenced atlas/font is validation exit `1` |
| `3` | `--expect` hash divergence or `mp diff` mismatch | determinism regression — inspect the diffed state (`--dump-state`, then `mp diff`) |
| `4` | toolchain / GPU / APK size-gate failure | fix environment, or meet `< 5,000,000 B (~4.77 MiB)` for the base APK |
| `5` | scene revision conflict (`REV_MISMATCH`) | re-read the scene and retry with the latest `--expect-rev` value (or pass `--force` to `mp scene undo` deliberately) |

### Pipeline snippet (PowerShell)

```powershell
mp validate my-game --json | Out-Null
if ($LASTEXITCODE -eq 1) { throw "schema bug: see validate --json report" }

mp sim my-game --ticks 600 --seed 42 --expect 04f1d8d81584f121 --json | Out-Null
switch ($LASTEXITCODE) {
    0 { Write-Host "determinism OK" }
    1 { throw "validation / usage error: see JSON report" }
    2 { throw "missing scene file or unreadable IO" }
    3 { throw "DETERMINISM REGRESSION: state_hash moved" }
    4 { throw "toolchain failure" }
    5 { throw "scene revision conflict (REV_MISMATCH)" }
}

mp snap --scene my-game/scenes/main.scene.json --tick 600 --out frame.png --json | Out-Null
if ($LASTEXITCODE -ne 0) { throw "render failed (exit $LASTEXITCODE)" }

mp build android --release --apk --json my-game | Out-Null
if ($LASTEXITCODE -eq 4) { throw "APK size gate / 16 KB gate breached" }
```

A release build needs a real keystore (`android/keystore.properties` or the
`MP_KEYSTORE_*` variables). Without one it exits `4` with
`error_class: "signing"` instead of quietly producing a debug-signed artifact;
add `--allow-debug-signing` only for a local size / 16 KB check.
Once packaging begins, it clears the requested variant's previous outputs,
including when the build later fails. A build-lock wait is reported on stderr.

### Pipeline snippet (POSIX shell)

```sh
mp validate my-game --json || exit "$?"
mp sim my-game --ticks 600 --seed 42 --expect 04f1d8d81584f121 --json || exit "$?"
mp snap --scene my-game/scenes/main.scene.json --tick 600 --out frame.png --json || exit "$?"
mp build android --release --apk --json my-game || exit "$?"
```

## Scaffolding notes

`mp new` writes `scenes/main.scene.json`, a JSON schema for the scene format,
root instructions describing this workflow, `mindpalace.toml`, `mp_host.json` and
a complete `android/` Gradle shell (wrapper included). The default project is
**data-only**: `mp build android` compiles the workspace `mp_player` crate,
which loads `mp_host.json` and renders the packaged scene, so no Rust build is
required in the project itself.

`--template 2d-arcade` writes the same layout with the starter scene; its
600-tick/seed-42 hash is the stable scaffold baseline `04f1d8d81584f121`.

`--template rust` instead writes a standalone Cargo project (`cdylib` plus a
host binary) with relative engine dependency paths (`--engine-path` selects
the checkout), an empty
`[workspace]`, and the 16 KB `.cargo/config.toml`. That directory is the Gradle
`mpRepoRoot`, so custom Rust systems build in place.

`mp new my-script --template luau` generates a compiled game with `mp_script`,
`[features] scripting = true` and `scripts/main.luau`. Keep `--!strict` first.
Run `mp check my-script --json` and inspect the `script` stage before relying on
simulation results. Stage 1 checks syntax and policy, not types. For strict type
checking install the official `luau-analyze` 0.751 on `PATH`; `not_installed`
means no external analysis ran. Analyze the project, not an isolated file: the
CLI supplies typed `mp` signatures on temporary copies. See the
[CLI reference](CLI_REFERENCE.md) and [Luau examples](GAME_DEV_GUIDE.md).

Use `mp sim my-script --ticks 600 --seed 42 --json` to establish the game's own
baseline. Never branch simulation on device audio or haptic results. The generated
plugin installs no audio bank. Script `storage_set/get` access session RAM only;
`storage_save/load/delete/flush` queue host operations, whose acceptance is not
completion. Default headless runs service isolated RAM, not desktop/browser saves.
After a scene request, resolve entity IDs in the active scene rather than assuming
that a true return means the new scene has loaded.

## Back press and saves

Rust Android scaffolds call `PlayerHost::new_with_plugin(&android_app,
Arc::new(MyGame))`: registration precedes scene loading and `audio_bank()`
installs once. Data-only games use `PlayerHost::new`.
Systems read `app.back_pressed()` during the next
fixed tick only when UI did not consume Back. Queue haptics
with `request_haptic`, and persistence with `request_storage(StorageRequest)`;
hosts service Android EngineShim, desktop FileStorage or browser localStorage.
Desktop/browser hydration happens before registration/init without a simulation
tick; invalid persisted namespaces fail startup instead of publishing partial RAM.
An unavailable browser accessor at startup selects nonpersistent RAM only.
Take one bounded owned request/reply snapshot per host turn, budget pending
provider replies against the 16 app reply slots, and defer follow-up requests
from callbacks until the next turn. Consume each already-applied reply once;
never pass it back to host-only `apply_storage_reply`, which invokes no callback
inline. Native reply drains must not consume replies reserved for script polling.
`dropped_storage_reply_count()` reports ring overflow.
Script `storage_flush()` takes no arguments and returns queue acceptance;
`storage_poll()` later reports `('flushed', '', nil)` or `('failed', '', reason)`
only for script-owned flushes, preserving unrelated host List/Flush replies.
Browser flush is a localStorage acknowledgement, not a power-loss guarantee.
Android flushes storage on Pause. Headless commands service RAM each tick with
no host storage I/O by default; opt into disk with `mp sim --storage-dir` and
provide explicit `--storage-seed` inputs for reproducibility.
Recorded replays include optional safe-area insets, rebuild authored UI on scene
changes and update layout before routing touches. Android rejects new letterbox
Down touches outside the canvas and clamps accepted pointer follow-ups.

- Back press arrives as `PlatformEvent::BackPress`. The player host answers
  with `UiCommand::ExitToHome` (Java: `moveTaskToBack`); a game with its own
  screens handles the event instead.
- Styled widget input is available through `GameApp::ui_events()` in fixed
  systems. Android and desktop route touch/back events into the app's bounded
  event sink. Events survive render-only frames and clear after the fixed tick,
  so a click is consumed once during catch-up ticks.
- The Android `StorageService` implementation encrypts saves with AES-256-GCM
  and AndroidKeyStore; desktop FileStorage and browser localStorage do not
  inherit that encryption guarantee. The service is asynchronous-shaped:
  `read`/`save`/`delete`/`list`/`flush` each produce one
  `PlatformEvent::StorageEvent`. Decode it with `mp_platform::decode_reply`.
- A `{"key":"slot1","error":"corrupted"}` reply marks the key; a later `save` or `delete`
  for that key clears the mark, so rewriting the value is the recovery path.
- Consent: `AdService::{request_consent, consent_status, show_privacy_options}`;
  results arrive as `PlatformEvent::ConsentEvent` (decode with `mp_platform::decode_consent_reply`).
  Wait for `ConsentReply::Status { can_request_ads: true, .. }` before loading
  an ad or banner: AdMob and LevelPlay begin SDK initialization on the first load.
- Play Games snapshots: `GameServices::{snapshot_open, snapshot_read, snapshot_commit}`
  with a `SnapshotConflictPolicy`; every result arrives on `GPGS_OP_RESULT`.
  Manual commits fail before open with `manual_conflict_resolution_unsupported`;
  unknown non-null policies fail with `unknown_conflict_policy`. Missing/null
  policies default to MostRecentlyModified. Inspect `ok`, `error` and `conflict`
  rather than treating dispatch as a successful save.
- Versioned saves: wrap a `Serialize`/`Deserialize` payload in
  `VersionedSave::new(1, data)`. `MemoryStorage::save_versioned` keeps it in RAM
  only; it does not survive process exit. For Android persistence, serialize
  with `to_bytes()` and call `EngineShim::storage_save(key, &bytes)`; the Android
  storage backend writes through AES-256-GCM with AndroidKeyStore keys. Read
  with `storage_read`, decode the `StorageEvent`, then use
  `VersionedSave::from_bytes_expecting(&bytes, 1)`. The in-memory
  `load_versioned(key, 1)` and the version-checked decoding helpers return
  `SaveError::VersionMismatch` when the slot was written by another format
  version, so a migration is explicit rather than a silent misread.
- Preview overlays: `mp preview --overlays safe-area,collisions,fps,ui`;
  `F1`–`F4` toggle, `Space` pauses, `Period` steps one tick.
