# Game Development Guide

MindPalace is an Android-first, deterministic 2D/3D Rust game engine built
around one rule: **everything an AI agent needs is reachable from `mp`
without opening the engine or `android/` by hand.**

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

Every project gets a lean root `AGENTS.md` (~35 lines) plus an on-demand
skill pack under `.agents/skills/mindpalace/`:

| Need | Read |
|---|---|
| Rust gameplay code | `references/rust-api.md` |
| Scenes & UI | `references/scene-and-ui.md` |
| Audio & effects | `references/audio-and-fx.md` |
| Ads, billing, Play Games | `references/play-services.md` |
| Store release | `references/android-release.md` |

Rust games start from one import: `use mp_runtime::prelude::*;`

## 3. The text-first loop

```powershell
mp validate my-game --json                                            # schema + assets (exit 1)
mp sim my-game --ticks 600 --seed 42 --json                           # deterministic hash (exit 3 on divergence)
mp snap --scene my-game/scenes/main.scene.json --json --out frame.png # PNG + ui diagnostics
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

Base builds contain **zero** SDK classes. Banners report their rendered
height (`height_px` via `decode_banner_reply`) so your HUD clears them
automatically. All service replies decode through typed Rust enums — see
`.agents/skills/mindpalace/references/play-services.md`.
