# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

[0.1.0]: https://github.com/mindpalace/mindpalace/releases/tag/v0.1.0
