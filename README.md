# MindPalace

Android-first deterministic 2D/3D Rust game engine & AI-native headless CLI.

[![Rust](https://img.shields.io/badge/rust-1.96%2B-orange)](https://www.rust-lang.org/)
[![Android 16 KB](https://img.shields.io/badge/Android-16%20KB%20page--size%20aligned-blue)](docs/ANDROID_AND_MONETIZATION.md)
[![Base APK](https://img.shields.io/badge/base%20arm64%20APK-%3C%205%2C000%2C000%20B-green)](docs/ANDROID_AND_MONETIZATION.md)
[![Version](https://img.shields.io/badge/version-v0.1.0-blue)](#)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

## Live screenshots

<table>
<tr>
<td align="center"><img src="docs/images/star-sweeper.png" width="260" alt="Star Sweeper 2D Arcade" /><br/><b>Star Sweeper (m2_arcade)</b> — 4.28 MiB arm64-v8a APK · 0 hot-loop heap allocs</td>
<td align="center"><img src="docs/images/hybrid-3d.png" width="260" alt="M4 Hybrid 3D + 2D HUD" /><br/><b>Hybrid 3D (m4_hybrid_3d)</b> — 3.84 MiB arm64-v8a APK · GLES3 depth + 2D MSDF HUD</td>
</tr>
</table>

## Why MindPalace?

1. **AI-native headless CLI** — `validate`, `sim`, `snap`, `bench`, `build android`, all with pure `--json` stdout and strict `0–4` exit codes, so agents can branch on results mechanically.
2. **Structural 60 Hz determinism** — `FixedClock`, Xoshiro256++ RNG, `BTreeMap`-ordered ECS iteration, and a canonical `state_hash` that agrees across host and Android with matching inputs. If a scene reads live UTC, pin the device run’s date with `mp sim --date`.
3. **Hard-enforced packaging limits** — base `arm64-v8a` APK strictly `< 5,000,000 B` and 16 KB ELF page-size alignment (`4/4` `LOAD` segments at `0x4000`, `zipalign -c -P 16 4` clean), enforced by `mp build android --release` and re-checkable on any artifact with `scripts/verify-16kb.ps1`; `scripts/verify-release-artifacts.ps1` audits badging, signing and debug symbols.
4. **Zero-overhead compile-out monetization** — `mindpalace.toml` switches for AdMob `25.5.0`, Unity LevelPlay `9.6.0`, Play Billing `9.1.0`, Play Games v2 `22.1.0`; the base APK contains no SDK classes (verified by DEX bytecode + manifest scans).
5. **Proven zero-allocation hot loops** — 9 automated `#[global_allocator]` integration test suites prove the simulation tick, motion, collision, quad batching, touch ingestion, audio mixer callback and OGG stream pull, warmed 3D uniform math, warmed HUD layout and the end-to-end `m2_arcade` tick allocate 0 heap bytes.
6. **Opt-in modular GLES3 3D** — `mp_render_3d` adds `0 KB` to 2D-only games and composites cleanly with `mp_render_2d` in a single `wgpu::CommandEncoder` (one clear, depth-tested 3D pass, `LoadOp::Load` 2D HUD overlay).

## Verified benchmarks & metrics

| Area | Metric | Verified value |
|---|---|---|
| Workspace quality | `cargo test --workspace --locked` (M11.5.6 host, verified 2026-12-13) | **788 passed, 0 failed** |
| Workspace quality | `cargo fmt --all -- --check` + `cargo clippy --workspace --all-targets --locked -- -D warnings` | M11.5.6 passed on Rust `1.96.0` with Android base crates also passing Clippy on Rust `1.100.1` |
| Workspace quality | zero-allocation suites | **9/9 ok, 0 allocations** (`mp_audio`, `mp_audio/zero_allocation_stream`, `mp_render_2d`, `mp_render_3d` uniform math, `mp_runtime`, `mp_runtime/zero_allocation_collision`, `mp_runtime/zero_allocation_ui`, `mp_runtime/zero_allocation_motion`, `m2_arcade`) |
| `m2_arcade` (2D Star Sweeper) | `arm64-v8a` base release APK (M11.5.6, verified 2026-12-13) | **4,553,594 B (4.34 MiB)** — size gate, `4/4` ELF `LOAD` at `0x4000`, `zipalign -c -P 16 4`, and no-SDK gates PASS |
| `m2_arcade` | release AAB (2026-12-13) | **8,988,740 B** |
| `m2_arcade` | determinism `state_hash` | **`ed1947465865795a`** (600 ticks, seed 42, `test-input.json`, 174 entities) |
| `m2_arcade` | snapshot `state_hash`, 600 ticks / seed 42 | **`f55156021c8928ca`** |
| fresh `2d-arcade` | simulation `state_hash`, 600 ticks / seed 42 | **`04f1d8d81584f121`** |
| `m4_hybrid_3d` (3D + 2D HUD) | `arm64-v8a` release APK (M11.5.6) | **4,023,522 B (3.84 MiB)** — 16 KB `4/4` `0x4000` + `zipalign` PASS |
| fresh `mp new --template rust` | `arm64-v8a` release APK | **4,325,190 B (4.13 MiB)** — 16 KB `4/4` `0x4000` + `zipalign` PASS |
| `m4_hybrid_3d` | lock/unlock stress | **50/50 cycles PASS**, constant PID, crash-free surface recreation |
| `mp bench --quads 2000 --frames 600` (release) | batch build avg / max | **0.2918 ms / 0.5343 ms** |
| `mp bench --quads 2000 --frames 600` (release) | p95 frame | **0.7599 ms** |
| Android lifecycle | lock/unlock + notification shade | 50/50 surface recreations without PID change; `LostFocus` pauses sim + audio; `AudioFocus` re-acquired safely |

The base APK ceiling is `< 5,000,000 B (~4.77 MiB)` with optional SDKs disabled.
An AAB contains multiple ABIs and is an upload bundle; its byte size is distinct
from an installed split APK. Benchmarks above are historical local measurements,
not frame-time guarantees for other hardware or scenes.

## 5-minute quickstart

```powershell
# Full workspace test suite (host)
cargo test --workspace --locked

# Toolchain + GPU check
cargo run -p mp_cli -- doctor

# Validate the Star Sweeper scene
cargo run -p mp_cli -- validate examples/m2_arcade

# Deterministic replay with a hash assertion (exit 3 on divergence)
cargo run -p mp_cli -- sim --ticks 600 --seed 42 --input examples/m2_arcade/test-input.json --expect ed1947465865795a --json examples/m2_arcade

# Interactive desktop preview with live hot reload
cargo run -p mp_cli -- preview examples/m2_arcade

# Headless hybrid 3D screenshot (writes hybrid-3d.png)
cargo run -p m4_hybrid_3d --release -- --snapshot hybrid-3d.png

# Build the Android APK through the project-local Gradle shell
cargo run -p mp_cli --release -- build android --release --apk --allow-debug-signing examples/m2_arcade
```

## Documentation

| Document | Contents |
|---|---|
| [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) | Toolchain, host setup, zero-alloc suites, Android builds, troubleshooting |
| [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md) | Every `mp` subcommand, flags, `--json` contract, exit codes, `mindpalace.toml` schema |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crate map, determinism guarantees, render pipeline composition, lifecycle model |
| [docs/ANDROID_AND_MONETIZATION.md](docs/ANDROID_AND_MONETIZATION.md) | 16 KB compliance, `< 5 MB` gate, feature-gated SDK matrix, JNI wire protocol |
| [docs/AI_AGENT_WORKFLOW.md](docs/AI_AGENT_WORKFLOW.md) | Headless verification loop and CI/agent exit-code branching |
| [docs/GAME_DEV_GUIDE.md](docs/GAME_DEV_GUIDE.md) | End-to-end game build: scaffold, assets, monetization ids, upload checklist |
| [CHANGELOG.md](CHANGELOG.md) | Keep-a-Changelog release history (M0–M4) |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Hard invariants and the exact local verification commands |
| [SECURITY.md](SECURITY.md) | Supported versions and how to report a vulnerability privately |

## Roadmap (planned / not yet implemented)

- `mp mcp` — stdio MCP server exposing `validate`/`sim`/`snap`/`build` to agent hosts.
- Declarative 3D scenes & glTF/OBJ mesh baking (`mp bake mesh`).
- Desktop 3D preview window and iOS export target.

## License

Dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
