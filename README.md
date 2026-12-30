# The game engine your agent can verify

**MindPalace** is an open-source Rust engine for 2D and hybrid 3D Android games,
built to ship to Google Play under a strict byte budget. Base `arm64-v8a` APKs
must stay below `5,000,000 B` (~4.77 MiB) and keep 16 KB page alignment (`4/4`
`LOAD` segments at `0x4000`, `zipalign -c -P 16 4`); the measured base example is
4.68 MB, while opt-in scripting is a separate 5.76 MB measurement, not a size
gate. Ads, billing, and Play Games are fail-closed opt-in SDKs compiled out of
the base APK by default. Play SDK opt-ins are not offline features and do not
gate consent automatically: a connected build must request consent and wait for
a permitting status before loading ads.

The core edit, validate, replay, and check workflow is offline once dependencies
are cached and needs no Android SDK, device, MindPalace account, or visual
editor. MindPalace focuses on headless self-verification and a bounded MCP
tool surface (`mp mcp --tools` `<= 8,192 B`, 12 tools) rather than claiming
the fewest raw documentation bytes; see [Benchmarks](BENCHMARKS.md). Edit JSON
scenes, Rust, or Luau, then use the same `mp` commands, JSON reports,
structured exit codes `0`–`5`, and repair hints; replay ten seconds of gameplay
after a change and check the result without opening a window.

**v0.21.0** is the current workspace version (`mp --version` reports `0.21.0`).

[Quickstart](docs/QUICKSTART.md) · [Getting started](docs/GETTING_STARTED.md) · [Agent quick reference](llms.txt) · [Game development guide](docs/GAME_DEV_GUIDE.md)

| Obsidian Sanctum · 3D Action | Lantern Harbor · 2D RPG | Aegis Protocol · Isometric 3D |
|:---:|:---:|:---:|
| <img src="docs/images/obsidian-sanctum.png" width="280" alt="Obsidian Sanctum: a dark stone courtyard lit by warm braziers and a glowing cyan obelisk with 4x MSAA, CSM shadows, 12 point lights, and a 2D hybrid HUD" /> | <img src="docs/images/lantern-harbor.png" width="280" alt="Lantern Harbor: a twilight harbor scene with custom WGSL water reflections, lantern glow, particles, catenary lantern ropes, and a cozy-RPG SDF HUD" /> | <img src="docs/images/aegis-protocol.png" width="280" alt="Aegis Protocol: an isometric orthographic 3D mech tactics battle with CSM shadows, tactical holographic grid, plasma targeting arc, and projected 3D-to-2D HUD" /> |
| `4x MSAA` · CSM · 12 Lights · Hybrid HUD | Custom WGSL Water & Glow · Particles · SDF UI | Orthographic `Camera3D` · Projected 3D→2D HUD |

All three `1280×720` screenshots are **100% live engine captures rendered directly by MindPalace v0.21.0** (reproduce with `cargo run --release --locked -p m4_hybrid_3d --example showcase_obsidian_sanctum`, `showcase_lantern_harbor`, or `showcase_aegis_protocol`).

## Quickstart: verify Star Sweeper

From the repository root, with Rust 1.96+, Cargo, and a C++17 compiler installed
([host setup](docs/GETTING_STARTED.md)); on Debian or Ubuntu, install
`libasound2-dev` and `pkg-config` for Linux `cpal`/`alsa-sys` first. Run:

```sh
cargo install --path crates/mp_cli --locked --force
# Or standalone from crates.io (via scripts/install.sh, scripts/install.ps1, or):
# cargo install mindpalace-cli --locked
mp doctor --record-engine-path . --json
mp capabilities --json
mp validate examples/m2_arcade --json
mp sim examples/m2_arcade --ticks 600 --seed 42 --date 2026-01-01 --input examples/m2_arcade/test-input.json --expect ed1947465865795a --json
```

For an optional faster first CLI build, run
`cargo build --profile fast -p mindpalace-cli --bin mp --locked` and invoke
`target/fast/mp` directly. It is not auto-installed; the `cargo install`
command above remains the installed workflow, and shipping Android releases
keep the unchanged size-optimized `release` profile.

At 60 Hz, 600 ticks cover ten seconds. The replay should return `state_hash`
`ed1947465865795a` and exit `0`. Try removing just `--input` and its filename:
the ship now gets no touches, the hash changes to `f55156021c8928ca`, and the
same assertion exits `3`.

Core validate, simulate, and replay workflows need no Android SDK, device,
MindPalace account, or visual editor. Once the toolchain and project
dependencies are cached, you can validate and simulate offline. Initial builds
may download dependencies.

## Build your own game

Start with a JSON scene, then edit `scenes/main.scene.json` in the new project
while the desktop preview is open. Save to see the scene reload.

```sh
mp new ../my-game --template 2d-arcade
mp sim ../my-game --ticks 600 --seed 42 --date 2026-01-01 --expect 04f1d8d81584f121 --json
mp preview ../my-game --phone-frame
```

- **2D:** Build an arcade shooter, tile puzzle, or card game with sprites, touch controls, UI widgets, and procedural sound. Use `--template rust` for custom systems, `--template luau` for sandboxed scripts, or `--template slice` for a playable vertical-slice starter.
- **Hybrid 3D:** Bake meshes to `MPM2` with `mp bake mesh` (skeletal skinning, morphs, animations, LODs, KTX2/Basis), light with CSM directional shadows and up to 16 point/spot lights, drive cameras with `Camera3DRig`, and overlay a 2D HUD. Use `--template 3d` for a starter, or render the showcases with `cargo run --release --locked -p m4_hybrid_3d --example showcase_obsidian_sanctum` (or `showcase_aegis_protocol`). Snapshots need a graphics adapter or software renderer.
- **Android:** After [Android setup](docs/ANDROID_AND_MONETIZATION.md), run `mp build android --release --apk --abi arm64-v8a ../my-game` with a release key; build a Play bundle with `mp build android --release --aab --abi all ../my-game`. Verify outputs cross-platform with `mp verify-artifacts` and `mp verify-device`. Ads, billing, and Play Games are fail-closed opt-in features: all SDK code is compiled out of the base APK, each enabled SDK requires its manifest IDs, and AdMob and LevelPlay are mutually exclusive. Play SDK opt-ins require network access and do not gate consent automatically; request consent and wait for `can_request_ads: true` before loading ads.
- **Web (Phase A & B):** With `wasm32-unknown-unknown` and exact `wasm-bindgen-cli 0.2.130` installed, run `mp doctor --web examples/m2_arcade --json` and `mp build web --release examples/m2_arcade` (or `examples/m4_hybrid_3d`). Output lands in `dist/web/` as an offline bundle (WebGPU with WebGL2 fallback, `mp_web::start_3d` / `DrawList3D` for Web 3D, zero Luau overhead for scriptless builds, no Play SDKs, optional `--portal itch|poki|crazygames` and `--validate-only`). Opt-in Luau scripting (`features.scripting = true`, `mp new --template luau`) additionally uses `wasi-sdk` 34+ via `WASI_SDK_PATH` and stages `scripts/**/*.luau`. Preview locally over loopback HTTP (never `file://`): `mp preview examples/m2_arcade --port 8080`.

## Verify a change

1. **Validate before editing.** Read `rev` from `mp validate ../my-game --json`. Pass it to `mp scene set` or `mp scene patch` with `--expect-rev` to avoid overwriting another edit.
2. **Replay the same run.** Record touches with `mp record ../my-game --out replay.json`, then pin the seed, input file, tick count, and UTC date in `mp sim`. For a device replay, match the device's UTC date. Save a baseline with `--dump-state before.json` and use `--expect-state before.json` after a change to find the first differing field.
3. **Check the screen separately.** A matching hash covers simulation state, not pixels. Capture the starter's first frame with `mp snap --scene "../my-game" --out "frame.png" --json` (requires a GPU or software renderer). The starter has no UI widgets. Once you add widgets, use `mp snap --scene "../my-game" --matrix --json` to audit their layout across phone aspect ratios.

For automation, start with `mp capabilities --json`. Budgeted commands such as
`mp sim` and `mp validate` enforce a strict **32,768 B** default JSON payload
limit. If `payload_truncated` is true, request `--verbose` for more detail.
Other commands can have different limits. Branch on exit codes **0–5**:

| Exit code | Meaning | Repair hint |
|---:|---|---|
| 0 | Success | Continue; JSON reports may carry bounded warnings. |
| 1 | Validation or usage error, including missing atlases or fonts referenced by a scene during `mp validate` | Fix the scene JSON, asset references, or flags using the report's `hint` and bounded errors. |
| 2 | Missing or unreadable direct input (such as the scene file itself) or other I/O error | Restore or fix the input path and permissions. |
| 3 | Simulation divergence | Inspect the diffed state (`--dump-state`, then `mp diff`) for the first changed field. |
| 4 | Toolchain, GPU, or rendering failure | Fix the toolchain, GPU, or renderer setup; for Android builds also check signing and the base APK `< 5,000,000 B` / 16 KB gates. |
| 5 | Scene revision conflict: revalidate before retrying the edit | Re-read the scene with `mp validate` and retry with the latest `rev`; pass `--force` to `mp scene undo` only deliberately. |

## What MindPalace does not do yet

- **Shipping:** Android ships APK/AAB builds. Web ships scriptless (Phase A) and opt-in Luau-scripted (Phase B) 2D and hybrid 3D bundles for HTTP(S) hosting without Play SDKs or `file://` launch; live Chromium WebGPU and forced-WebGL2 pixel smoke runs in CI. The desktop preview is for development only.
- **3D:** Forward hybrid rendering with Reverse-Z `Depth32Float`, `1x`/`4x` MSAA, CSM directional shadows, up to 16 point/spot lights, `MPM2` skeletal skinning/morphs/animations, `Camera3DRig`, and Web 3D (`start_3d`, `DrawList3D`); no deferred PBR pipeline, global illumination, or visual 3D scene editor yet.
- **2D physics:** Up to 512 rigid bodies and 1,024 contacts (`MAX_BODIES = 512`, `MAX_CONTACTS = 1,024`; `mp bench --physics` benchmarks up to 256 bodies), without continuous collision detection (CCD) or sensors in the rigid-body solver.
- **Networking:** No built-in online play or multiplayer.
- **Text:** No string-table localization, contextual Arabic shaping, or bidirectional text layout (bidi).
- **Authoring:** No visual editor. Work in scene files, Rust, or Luau.

## Verified benchmarks & metrics

**Host tests.** Results for `cargo test --workspace --locked` (add `--release` for release builds). Each measured Rust `1.96.0` run covered 188 harnesses, 165 nonempty, with 0 failed or ignored.

| Rust | Workspace profile | Harnesses | Passed | Failed | Ignored |
|---|---|---:|---:|---:|---:|
| `1.96.0` | debug | 188 | 1,519 | 0 | 0 |
| `1.96.0` | release | 188 | 1,518 | 0 | 0 |
| `1.100.1` | debug | — | 1,519 | — | — |

No full release workspace run on Rust `1.100.1`. Each workspace run passed
7/7 distinct Java 21 scenarios. `cargo fmt --all -- --check` passed on Rust
`1.96.0`; `cargo clippy --workspace --all-targets --locked -- -D warnings` passed on both compilers.

**Warmed runtime.** On each compiler, 18/18 release zero-allocation suites
passed (31/31 tests; 36/36 suite runs across `1.96.0` and `1.100.1`). The
measured paths, including simulation, physics, 3D math/uniforms/culling,
rendering resource reuse, audio mixing, and HUD/UI capacity paths, made zero
Rust heap allocations after warm-up. `mp_script` recorded `rust_allocs=0` and a
0 B Lua memory delta over 600 ticks across both `zero_allocation` and
`verb_allocations`. The Lua heap is bounded; the delta measures net growth, not
every allocation.

**Determinism.** All six locked hashes matched across the 2×2 matrix of Rust
`1.96.0` and `1.100.1` × debug and release (24/24 checks via
`scripts/verify-determinism-matrix.sh`).

| 600-tick run | Locked hash |
|---|---|
| Star Sweeper, replay | `ed1947465865795a` |
| Star Sweeper, no input | `f55156021c8928ca` |
| Fresh `2d-arcade` scaffold | `04f1d8d81584f121` |
| 2D physics world | `fa0e4d70d541df7e` |
| Luau state | `a323325b725f8342` |
| `Collider2d` + `Material2d` scene | `9e9b590658d43904` |

**CPU timing.** A release `mp bench --physics` run averaged **0.27 ms/step**
at 256 bodies over 1,000 frames. This is a prior measurement on one CPU, not a performance gate.

**Android size.** The latest recorded `arm64-v8a` example APKs (M18.1, matched
with [Android and monetization](docs/ANDROID_AND_MONETIZATION.md)) apply the
enforced `< 5,000,000 B` (~4.77 MiB) gate to the base APK only. These
measurements are not AAB sizes or guarantees for other games.

| Release APK | Measured size | Comparison |
|---|---:|---|
| Base `m2_arcade` (M18.1) | 4,683,386 B (4.68 MB) | Enforced: `< 5,000,000 B` (~4.77 MiB) |
| Opt-in scripting (M18.1) | 5,763,905 B (5.76 MB) | Measured separately: `< 6,000,000 B`, not a size gate |

The scripting APK passed `zipalign -c -P 16 4` with `4/4 LOAD` segments aligned
to `0x4000` (16 KB). Release builds without a release key fail unless you pass
`--allow-debug-signing` for local checks. Never publish an artifact marked
`release_signing=debug-fallback`. See [Benchmarks](BENCHMARKS.md) for the full
agent-surface budget table and cross-engine comparison caveats.

## Structural reading footprint

MindPalace's primary advantage is **headless self-verification without an open
GUI editor** and a **bounded MCP tool surface** (`mp mcp --tools <= 8,192 B`,
12 tools), not the fewest raw documentation bytes. Along the structural
documentation path below, MindPalace is mid-table at ~28 KB and continues
working toward `< 6 KB`. See [Benchmarks](BENCHMARKS.md) for the 21-engine
comparison context and methodology caveats.

| Path | Bytes to first line | Ratio |
|---|---:|---:|
| MindPalace measured path | 28,161 B | 1.0× |
| Godot 4.8 baseline | 80,245–160,021 B | ~2.9×–5.7× larger |

The Skill Pack is a +5.9 KB routing layer over the bare CLI; it does not reduce
raw documentation bytes.

## Documentation

- [Getting started](docs/GETTING_STARTED.md) · [Game development guide](docs/GAME_DEV_GUIDE.md) · [Android and monetization](docs/ANDROID_AND_MONETIZATION.md). APK builds run `:app:verifyApk` and support single-ABI releases; AABs require `--abi all`.
- [Agent workflow](docs/AI_AGENT_WORKFLOW.md) · [CLI reference](docs/CLI_REFERENCE.md) · [llms.txt](llms.txt). Skill pack v33 has identity `e358374612ad2af9`. Run `mp doctor --api-diff --json` in a project to check compatibility.
- For Luau `mp.*` callbacks, start with `references/rust-api.md` in the generated pack or the [game development guide](docs/GAME_DEV_GUIDE.md). `mp capabilities --json` lists CLI commands, not script functions.
- [Architecture](docs/ARCHITECTURE.md) · [3D status (M12.1)](docs/ARCHITECTURE.md#3d-status-m121) · [Safety](docs/SAFETY.md) · [Benchmarks](BENCHMARKS.md). See how `CameraView::fit_design` centers the design space and how the HUD overlays the 3D pass.
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## License

Dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
