# The game engine your agent can verify

**MindPalace** is an open-source Rust engine for 2D and hybrid 3D Android games.
Its deterministic simulation lets you replay ten seconds of gameplay after a
change and check the result without opening a window. You and your coding agent
use the same `mp` commands, JSON reports, and exit codes.

**v0.15.0 (upcoming)** is not yet published. The Cargo workspace and `mp --version` still report `0.1.0`.

[Getting started](docs/GETTING_STARTED.md) · [Agent quick reference](llms.txt) · [Game development guide](docs/GAME_DEV_GUIDE.md)

| Star Sweeper · `m2_arcade` | Hybrid 3D · `m4_hybrid_3d` |
|:---:|:---:|
| <img src="docs/images/star-sweeper.png" width="210" alt="A ship firing at asteroids below the score and health display" /> | <img src="docs/images/hybrid-3d.png" width="210" alt="A lit 3D cube beneath a 2D title panel" /> |

## Quickstart: verify Star Sweeper

From the repository root, with Rust 1.96+, Cargo, and a C++17 compiler installed
([host setup](docs/GETTING_STARTED.md)), run:

```sh
cargo install --path crates/mp_cli --locked
mp doctor --record-engine-path . --json
mp capabilities --json
mp validate examples/m2_arcade --json
mp sim examples/m2_arcade --ticks 600 --seed 42 --date 2026-01-01 --input examples/m2_arcade/test-input.json --expect ed1947465865795a --json
```

At 60 Hz, 600 ticks cover ten seconds. The replay should return `state_hash`
`ed1947465865795a` and exit `0`. Try removing just `--input` and its filename:
the ship now gets no touches, the hash changes to `f55156021c8928ca`, and the
same assertion exits `3`.

No Android SDK, device, or MindPalace account is required for this replay.
Once the toolchain and project dependencies are cached, you can validate and
simulate offline. Initial builds may download dependencies.

## Build your own game

Start with a JSON scene, then edit `scenes/main.scene.json` in the new project
while the desktop preview is open. Save to see the scene reload.

```sh
mp new ../my-game --template 2d-arcade
mp sim ../my-game --ticks 600 --seed 42 --date 2026-01-01 --expect 04f1d8d81584f121 --json
mp preview ../my-game --phone-frame
```

- **2D:** Build an arcade shooter, tile puzzle, or card game with sprites, touch controls, UI widgets, and procedural sound. Use `--template rust` for custom systems or `--template luau` for sandboxed scripts.
- **Hybrid 3D:** Bake meshes with `mp bake mesh` and overlay a 2D HUD. Render the cube example with `cargo run --locked -p m4_hybrid_3d --release -- --snapshot hybrid-3d.png`. Snapshots need a graphics adapter or software renderer.
- **Android:** After [Android setup](docs/ANDROID_AND_MONETIZATION.md), run `mp build android --release --apk --abi arm64-v8a ../my-game` with a release key. Ads, billing, and Play Games are opt-in.

## Verify a change

1. **Validate before editing.** Read `rev` from `mp validate ../my-game --json`. Pass it to `mp scene set` or `mp scene patch` with `--expect-rev` to avoid overwriting another edit.
2. **Replay the same run.** Record touches with `mp record ../my-game --out replay.json`, then pin the seed, input file, tick count, and UTC date in `mp sim`. For a device replay, match the device's UTC date. Save a baseline with `--dump-state before.json` and use `--expect-state before.json` after a change to find the first differing field.
3. **Check the screen separately.** A matching hash covers simulation state, not pixels. Capture the starter's first frame with `mp snap --scene "../my-game" --out "frame.png" --json` (requires a GPU or software renderer). The starter has no UI widgets. Once you add widgets, use `mp snap --scene "../my-game" --matrix --json` to audit their layout across phone aspect ratios.

For automation, start with `mp capabilities --json`. Budgeted commands such as
`mp sim` and `mp validate` enforce a strict **32,768 B** default JSON payload
limit. If `payload_truncated` is true, request `--verbose` for more detail.
Other commands can have different limits. Branch on exit codes **0–5**:

| Exit code | Meaning |
|---:|---|
| 0 | Success |
| 1 | Validation or usage error, including missing atlases or fonts referenced by a scene during `mp validate` |
| 2 | Missing or unreadable direct input (such as the scene file itself) or other I/O error |
| 3 | Simulation divergence |
| 4 | Toolchain, GPU, or rendering failure |
| 5 | Scene revision conflict: revalidate before retrying the edit |

## What MindPalace does not do yet

- **Shipping:** Android only. Web is next but has not shipped. The desktop preview is for development only.
- **3D:** Basic hybrid rendering, without shadows or rigged characters.
- **2D physics:** Up to 256 rigid bodies, without continuous collision detection (CCD) or sensors in the rigid-body solver.
- **Networking:** No built-in online play or multiplayer.
- **Text:** No string-table localization, contextual Arabic shaping, or bidirectional text layout (bidi).
- **Authoring:** No visual editor. Work in scene files, Rust, or Luau.

## Verified benchmarks & metrics

**Host tests.** Results for `cargo test --workspace --locked` (add `--release` for release builds). Each run covered 174 harnesses, 151 nonempty.

| Rust | Workspace profile | Harnesses | Passed | Failed | Ignored |
|---|---|---:|---:|---:|---:|
| `1.96.0` | debug | 174 | 1,345 | 0 | 0 |
| `1.96.0` | release | 174 | 1,344 | 0 | 0 |
| `1.100.1` | debug | 174 | 1,345 | 0 | 0 |

No full release workspace run on Rust `1.100.1`. Each workspace run passed
7/7 distinct Java 21 scenarios. `cargo fmt --all -- --check` passed on Rust
`1.96.0`; `cargo clippy --workspace --all-targets --locked -- -D warnings` passed on both compilers.

**Warmed runtime.** On each compiler, 13/13 release zero-allocation suites
passed (20/20 tests). The measured paths, including simulation, physics, audio
mixing, and HUD layout, made zero Rust heap allocations after warm-up.
`mp_script` recorded `rust_allocs=0` and a 0 B Lua memory delta over 600 ticks.
The Lua heap is bounded; the delta measures net growth, not every allocation.

**Determinism.** All five locked hashes matched across the 2×2 matrix of Rust
`1.96.0` and `1.100.1` × debug and release (20/20 checks).
Four additional direct checks of optimized Star Sweeper builds also passed.

| 600-tick run | Locked hash |
|---|---|
| Star Sweeper, replay | `ed1947465865795a` |
| Star Sweeper, no input | `f55156021c8928ca` |
| Fresh `2d-arcade` scaffold | `04f1d8d81584f121` |
| 2D physics world | `7b0025d3cffb17d5` |
| Luau state | `a323325b725f8342` |

**CPU timing.** A release `mp bench --physics` run averaged **0.27 ms/step**
at 256 bodies over 1,000 frames. This is a prior measurement on one CPU, not a performance gate.

**Android size.** The latest recorded `arm64-v8a` example APKs (M18.1) predate
v0.15.0. The `< 5 MB` gate applies to the base APK only. These measurements
are not AAB sizes or guarantees for other games.

| Release APK | Measured size | Comparison |
|---|---:|---|
| Base `m2_arcade` | 4,683,386 B (4.68 MB) | Enforced: `< 5,000,000 B (~4.77 MiB)` |
| Opt-in scripting | 5,763,905 B (5.76 MB) | Measured separately: `< 6 MB`, not a size gate |

The scripting APK passed `zipalign -c -P 16 4` with `4/4 LOAD` segments aligned
to `0x4000` (16 KB). Release builds without a release key fail unless you pass
`--allow-debug-signing` for local checks. Never publish an artifact marked
`release_signing=debug-fallback`.

## Documentation

- [Getting started](docs/GETTING_STARTED.md) · [Game development guide](docs/GAME_DEV_GUIDE.md) · [Android and monetization](docs/ANDROID_AND_MONETIZATION.md). APK builds run `:app:verifyApk` and support single-ABI releases; AABs require `--abi all`.
- [Agent workflow](docs/AI_AGENT_WORKFLOW.md) · [CLI reference](docs/CLI_REFERENCE.md) · [llms.txt](llms.txt). Skill pack v32 has identity `2c5b4205d6194c68`. Run `mp doctor --api-diff --json` in a project to check compatibility.
- For Luau `mp.*` callbacks, start with `references/rust-api.md` in the generated pack or the [game development guide](docs/GAME_DEV_GUIDE.md). `mp capabilities --json` lists CLI commands, not script functions.
- [Architecture](docs/ARCHITECTURE.md) · [3D status (M12.1)](docs/ARCHITECTURE.md#3d-status-m121). See how `CameraView::fit_design` centers the design space and how the HUD overlays the 3D pass.
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## License

Dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
