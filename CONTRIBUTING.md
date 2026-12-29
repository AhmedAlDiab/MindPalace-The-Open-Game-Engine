# Contributing

MindPalace is Android-first with hard, machine-checked invariants. Run the
workspace checks below before opening a PR. CI also checks the two locked
replays and runs the Android Rust cross-checks.

## Hard invariants

Report host test totals from the unfiltered workspace run. Counting `#[test]`
attributes includes Android-only tests that the host cannot execute. Capture
`mp schema digest` as raw stdout bytes for reproducible hashes. Windows
PowerShell 5.1 redirection can change the encoding and line endings.

1. **Zero host bloat on Android.**
   `cargo tree -p m2_arcade --target aarch64-linux-android` (and likewise for
   `m4_hybrid_3d`) must never pull `fdsm`, `image`, `cpal`, `schemars`,
   `winit`, `clap`, `png`, `notify`, or `mp_tools`. Host-only code stays behind
   `[target.'cfg(not(target_os = "android"))'.dependencies]`. `lewton` is the
   one third-party crate in the Android `mp_audio` graph (it decodes OGG, and
   decoding is game-thread work by design); Fat LTO drops it from a game that
   never decodes OGG.
2. **Zero hot-loop heap allocations.** The fixed simulation tick, warmed
   `QuadBatch::build`/`draw_ranges`, `GameApp::quads_into`, touch ingestion, the
   audio mixer/AAudio callback (including `StreamSink::pull`) and the 3D uniform
   and culling paths must allocate **0 heap bytes**, proven by the 18
   `#[global_allocator]` integration suites (18/18 suites, 31/31 tests on each
   compiler; 36/36 suite runs across Rust `1.96.0` and `1.100.1`).
3. **Packaging ceiling.** Base `arm64-v8a` release APK strictly
   `< 5,000,000 B (~4.77 MiB)`, `4/4` ELF `LOAD` segments at `0x4000`
   (16 KB), `zipalign -c -P 16 4` clean, `cdylib`-only Android library with
   `android_main` / `GameActivity_onCreate` / JNI entry symbols exported
   (`GLOBAL DEFAULT`).
4. **Determinism.** Fixed `1/60 s` step, Xoshiro256++ RNG, ascending
   `StableId` iteration; all six locked hashes must not move across the 2×2
   Rust `1.96.0`/`1.100.1` × debug/release matrix (24/24 checks via
   `scripts/verify-determinism-matrix.sh`): Star Sweeper replay
   `ed1947465865795a`, Star Sweeper no-input `f55156021c8928ca`, fresh
   `2d-arcade` scaffold `04f1d8d81584f121`, 2D physics world
   `fa0e4d70d541df7e`, Luau state `a323325b725f8342`, and
   `Collider2d` + `Material2d` scene `9e9b590658d43904`.
5. **Lifecycle safety.** `GpuContext` retained across surface
   terminate/init; audio callbacks set atomics only and never close the
   AAudio stream from inside a callback.

## Local verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# The 18 zero-allocation suites (18/18 suites, 31/31 tests):
cargo test --release --locked -p mindpalace-audio --test zero_allocation --test zero_allocation_stream -- --test-threads=1
cargo test --release --locked -p mindpalace-core --test zero_allocation_3d -- --test-threads=1
cargo test --release --locked -p mindpalace-mobile-kit --test zero_allocation -- --test-threads=1
cargo test --release --locked -p mindpalace-physics-2d --test zero_allocation -- --test-threads=1
cargo test --release --locked -p mindpalace-render --test zero_allocation -- --test-threads=1
cargo test --release --locked -p mindpalace-render-2d --test zero_allocation -- --test-threads=1
cargo test --release --locked -p mindpalace-render-3d --test zero_allocation --test zero_allocation_phase3a -- --test-threads=1
cargo test --release --locked -p mindpalace-runtime --test zero_allocation --test zero_allocation_collision --test zero_allocation_grid --test zero_allocation_motion --test zero_allocation_ui --test ui_capacity_zero_alloc -- --test-threads=1
cargo test --release --locked -p mindpalace-script --test zero_allocation --test verb_allocations -- --test-threads=1
cargo test --release --locked -p m2_arcade --test zero_allocation -- --test-threads=1

# Determinism (24/24 matrix across Rust 1.96.0/1.100.1 × debug/release):
bash scripts/verify-determinism-matrix.sh

# Cross-OS Android packaging gates (after `mp build android --release --apk <example>`):
mp verify-artifacts --apk examples/m2_arcade/android/app/build/outputs/apk/release/app-arm64-v8a-release.apk --expect-feature none
# Optional Windows PowerShell scripts:
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-16kb.ps1 -Example m2_arcade
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-16kb.ps1 -Example m4_hybrid_3d
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-feature-gating.ps1 -Apk examples/m2_arcade/android/app/build/outputs/apk/release/app-arm64-v8a-release.apk -Expect none

# Android tree bloat check:
cargo tree -p m4_hybrid_3d --target aarch64-linux-android
```

The five PowerShell packaging and device scripts are Windows-only local or
release gates. CI does not run them on every PR: `verify-16kb.ps1`,
`verify-feature-gating.ps1`, `verify-release-artifacts.ps1`,
`verify-android-launch.ps1`, and `stress-lock-unlock.ps1`.

`tests/fixtures/tone.ogg` (the OGG decode/stream fixture) lives only under a
crate's `tests/` directory and must never be packaged into an APK or AAB.

## Style

- Rust 2024 edition; `cargo fmt` clean; no clippy warnings (`-D warnings`).
- Public API additions are additive; keep `mp_render_2d`'s surface backward
  compatible (M4's pipeline work is the model: additive trait + adapter).
- Scenes are strict JSON (`deny_unknown_fields`); bump `SCENE_VERSION` and the
  schema only with a migration note in `CHANGELOG.md`.
- Keep the public docs (`README.md`, `docs/`, `CHANGELOG.md`,
  `CONTRIBUTING.md`) free of internal planning references and local absolute
  paths — the public-mirror scanner enforces this.

## License

By contributing you agree that your contributions are dual-licensed under the
[MIT License](LICENSE-MIT) and the [Apache License 2.0](LICENSE-APACHE).
