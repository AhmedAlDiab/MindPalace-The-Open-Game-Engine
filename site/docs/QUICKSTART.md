# MindPalace Quickstart

Go from zero to a validated, simulated, snapshotted, and browser-ready game in six commands.

## 1. Install `mp`

```sh
# POSIX (Linux / macOS)
curl -fsSL https://raw.githubusercontent.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/main/scripts/install.sh | bash

# Windows (PowerShell)
irm https://raw.githubusercontent.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/main/scripts/install.ps1 | iex

# Or from crates.io (Rust 1.96+)
cargo install mindpalace-cli --locked
```

On Debian/Ubuntu, install `libasound2-dev pkg-config` first; add `mesa-vulkan-drivers` for headless snapshots without a GPU.

## 2. Scaffold a Luau game

```sh
mp new my-game --template luau
```

Use `--template rust`, `--template 2d-arcade`, `--template 3d`, or `--template slice` to start with Rust or 3D.

## 3. Run the full project gate

```sh
mp check my-game --json
```

Exits `0` when scripts, scene schema, asset paths, simulation, and snapshot checks all pass. Branch on exit codes `0`–`5` (`mp explain <code>` explains any code).

## 4. Run a deterministic 10-second simulation

```sh
mp sim my-game --ticks 600 --seed 42 --date 2026-01-01 --json
```

Replays at 60 Hz with a pinned seed and UTC date, returning a repeatable `state_hash`.

## 5. Capture a headless frame

```sh
mp snap --scene my-game --out frame.png --json
```

Renders `frame.png` without opening a window. Add `--matrix` to audit UI layout across phone aspect ratios.

## 6. Preview or build for the web

```sh
# Interactive desktop preview with hot reload
mp preview my-game --phone-frame

# Build an offline WebAssembly bundle (auto-generates mp_web.json)
mp build web my-game
mp preview my-game --port 8080
```

Release and `[profile.web]` builds enforce the standing WASM ceilings fail-closed (exit `3`): `8 MiB` raw / `3 MiB` gzip (scriptless) and `10 MiB` raw / `4 MiB` gzip (Luau). Pass `--debug` for unoptimized local iteration.

## Next steps

- [Getting Started](GETTING_STARTED.md) — host setup, Android SDK/NDK, and full verification suites
- [Game Dev Guide](GAME_DEV_GUIDE.md) — Rust, Luau, 2D/3D APIs, audio, physics, and UI
- [CLI Reference](CLI_REFERENCE.md) — every `mp` subcommand, flag, JSON contract, and exit code
