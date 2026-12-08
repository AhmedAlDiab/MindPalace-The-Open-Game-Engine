# `mp` CLI Reference

The `mp` binary (`crates/mp_cli`) is the single entry point for AI agents and
humans. Build it with `cargo build -p mp_cli --release` (binary:
`target/release/mp`).

## Subcommands

| Command | Flags | Description |
|---|---|---|
| `mp new <path>` | `--name <N>`, `--template empty\|2d-arcade` | Scaffold a project: scene JSON, JSON schema, `AGENTS.md`, `mindpalace.toml` |
| `mp validate [path]` | `--json` | Validate a project manifest + main scene (strict `deny_unknown_fields`) and referenced assets; `path` may be a project dir or a scene file |
| `mp sim [path]` | `--ticks <N=600>`, `--seed <N=42>`, `--input <replay.json>`, `--dump-state <file>`, `--expect <hash>`, `--json` | Run the deterministic 60 Hz simulation; `--expect` exits `3` on hash divergence |
| `mp snap` | `--scene <file>` (required), `--tick <N=0>`, `--seed <N=1>`, `--out <png=snap.png>`, `--width`, `--height`, `--json` | Render one frame offscreen to PNG at the scene canvas size (or explicit size) |
| `mp preview [path]` | `--phone-frame`, `--shader <file.wgsl>` | Interactive `winit` desktop preview at fixed 60 Hz with live scene/shader hot reload |
| `mp bench` | `--quads <N=2000>`, `--frames <N=600>`, `--json` | Measure reusable quad-batch build + headless frame times |
| `mp doctor` | `--json` | Check the Rust toolchain and the GPU adapter |
| `mp bake font <ttf\|otf>` | `--out <prefix>`, `--size <px=48>`, `--px-range <px=4>`, `--charset <ascii\|literal>` | Bake a font to `.msdf.rgba` + `.msdf.json` (+ host-only `.msdf.png`) |
| `mp bake atlas <png>` | `--out <prefix>`, `--frames <map.json>` | Bake a PNG atlas to raw `.rgba` + `.atlas.json` |
| `mp build android [path]` | `--release`, `--apk` (default), `--aab` (implies `--release`), `--features <csv>`, `--json` | Build APK/AAB through the project-local `android/` Gradle shell; release runs the 16 KB + size gates |

### Examples

```powershell
mp new my-game --name "My Game" --template 2d-arcade
mp validate examples/m2_arcade --json
mp sim examples/m2_arcade --ticks 600 --seed 42 --input examples/m2_arcade/test-input.json --expect 1781c3e031c5840f --json
mp sim my-game --ticks 600 --seed 42 --dump-state state.json
mp snap --scene examples/m2_arcade/scenes/game.scene.json --tick 600 --seed 42 --out frame.png --width 1080 --height 2400 --json
mp preview examples/m2_arcade --phone-frame
mp bench --quads 2000 --frames 600 --json
mp bake font Silkscreen-Regular.ttf --out assets/fonts/silkscreen --size 48 --px-range 4
mp bake atlas art.png --out assets/textures/ui --frames frames.json
mp build android --release --apk examples/m2_arcade
mp build android --release --aab --json examples/m2_arcade
```

## `--json` contract

With `--json`, stdout is **pure JSON** (single object, no log lines). For
`mp build android --json`, Gradle output is streamed to **stderr** so stdout
stays parseable, and Gradle is always invoked with `--no-daemon` (on Windows
the daemon otherwise inherits the caller's stdout/stderr handles and the
pipe never closes).

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Validation / usage error (bad schema, unknown flags, manifest conflict) |
| `2` | Asset / IO error (missing scene, texture, font) |
| `3` | Simulation divergence (`--expect` hash mismatch) |
| `4` | Toolchain / GPU failure, or the base-release APK size gate (`>= 5,000,000 B` / `>= 5.0 MiB`) |

## `mindpalace.toml` schema

```toml
[project]
name = "My Game"            # optional; defaults to the directory name
main_scene = "scenes/main.scene.json"   # optional

[game]
id = "com.example.mygame"   # Android applicationId
name = "My Game"
version = "0.1.0"
orientation = "portrait"    # or "landscape"

[features]
ads = false                 # requires ad_provider when true
ad_provider = "admob"       # "admob" XOR "levelplay"
billing = false             # Play Billing
play_games = false          # Play Games Services v2
audio = true
complex_text = false

[android]
min_sdk = 27
target_sdk = 36
version_code = 1
version_name = "0.1.0"
```

`[features]` maps to the fixed Cargo feature list (`monetization-admob`,
`monetization-levelplay`, `billing-googleplay`, `play-games`); the two ad
providers are mutually exclusive and rejected with exit code `1` if both are
enabled. `mp build android --features` overrides the manifest for one build.
