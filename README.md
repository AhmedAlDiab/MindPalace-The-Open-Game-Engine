# MindPalace

An agentic Rust game engine built for mobile.

MindPalace pairs a deterministic fixed-timestep runtime with a tiny,
size-focused Rust core. The same game logic is validated headlessly, previewed
on a workstation, and shipped in a small mobile binary. Scenes are plain JSON,
so an AI agent can generate, inspect and diff them directly.

**Status: M1 complete.** M1 adds the `mp` command-line toolchain, a schema-backed
scene format, a deterministic simulation with replayable input, SDF-rendered
PNG snapshots, and a live desktop preview with scene and shader hot reload. The
M0 Android proof still boots, survives lifecycle churn, and produces 16 KB-
aligned arm64 and x86_64 release APKs under the 5 MB budget.

## Repository layout

| Path | Purpose |
| :--- | :--- |
| `crates/mp_core` | Deterministic RNG, stable IDs, fixed-timestep timing, colors |
| `crates/mp_platform` | Lifecycle vocabulary and platform service seams |
| `crates/mp_ecs` | Small archetype ECS with stable entity IDs |
| `crates/mp_schema` | Scene JSON types, strict parsing and semantic validation |
| `crates/mp_runtime` | Deterministic app loop, scene build, snapshots, replays |
| `crates/mp_render` | Lazy `wgpu` device, Android surface lifecycle, SDF pass |
| `crates/mp_desktop` | `winit` preview window with scene/shader hot reload |
| `crates/mp_tools` | Host-only helpers: scaffolding, validation, PNG readback |
| `crates/mp_cli` | The `mp` binary: `new`, `validate`, `sim`, `snap`, `preview`, `doctor` |
| `crates/mp_android` | `GameActivity` event pump, JNI host, desktop stub |
| `crates/mp_audio` | Audio mixer scaffolding |
| `examples/m0_surface` | M0 acceptance app: lifecycle-proof cycling surface |
| `scripts/verify-16kb.ps1` | 16 KB alignment, APK size and `zipalign` gate |
| `scripts/stress-lock-unlock.ps1` | 50-cycle lock/unlock lifecycle stress test |

Detailed architecture notes live in the private development repository.

## Requirements

- Rust 1.85+ (M1 was verified with 1.96)
- Desktop preview: a Vulkan, D3D12 or Metal capable GPU
- Android: `rustup target add aarch64-linux-android x86_64-linux-android`,
  `cargo-ndk` 4.1+, Android SDK platform 36 and NDK `28.2.13676358`
- JDK 17+ (the Android example was verified with JDK 25)
- Gradle 9.3.1 (the wrapper downloads it)

## Build the CLI

```powershell
cargo build -p mp_cli --release
```

The binary is `target/release/mp` (`mp.exe` on Windows). Add it to `PATH` or
call it by path.

## Quick start

```powershell
mp new my-game
mp validate my-game
mp sim my-game --ticks 600 --seed 42 --json
mp snap --scene my-game/scenes/main.scene.json --tick 0 --out frame.png
mp preview my-game --phone-frame
```

`mp new` writes `scenes/main.scene.json`, a JSON schema for the scene format and
an `AGENTS.md` describing the workflow to an AI agent.

### Deterministic simulation

`mp sim` runs the same fixed 60 Hz ticks on every machine and prints a canonical
`state_hash` over a sorted, normalized snapshot.

```powershell
# Replay recorded pointer input.
mp sim my-game --ticks 600 --seed 42 --input input.json --json

# Fail with exit code 3 if the hash moved.
mp sim my-game --ticks 600 --seed 42 --expect 04f1d8d81584f121

# Write the exact snapshot that produced the hash.
mp sim my-game --ticks 600 --seed 42 --dump-state state.json
```

Exit codes: `0` success, `1` validation, `2` asset, `3` simulation divergence,
`4` toolchain/GPU.

### Snapshot rendering

`mp snap` renders one frame offscreen to PNG using the same SDF pipeline as the
desktop preview, at the scene canvas size or an explicit `--width`/`--height`.

### Desktop preview

`mp preview` opens a `winit` window at a fixed 60 Hz. Hovering does nothing;
left-drag moves the entity like a touch. Saving the scene file reloads it live;
`--shader path.wgsl` additionally watches and reloads a WGSL file. Invalid JSON
or WGSL is reported in the console while the last valid frame stays on screen.

```powershell
mp preview my-game --phone-frame
mp preview my-game --shader my-game/shaders/sdf.wgsl
```

`mp doctor --json` checks the Rust toolchain and the GPU adapter.

## Android example (M0 surface)

```powershell
cd examples/m0_surface/android
$env:JAVA_HOME = "<path-to-jdk>"
.\gradlew.bat :app:assembleRelease --no-daemon
```

`preBuild` compiles the Rust library for both ABIs with `cargo ndk`. Per-ABI
splits are intentional: a universal APK would carry two native libraries and
exceed the size budget.

```text
app/build/outputs/apk/release/app-arm64-v8a-release.apk
app/build/outputs/apk/release/app-x86_64-release.apk
```

Set `JAVA_HOME` to a JDK, and make sure
`examples/m0_surface/android/local.properties` contains `sdk.dir`.
`ANDROID_NDK_HOME` is optional: the Gradle task falls back to
`<sdk.dir>/ndk/28.2.13676358`. Release builds are signed with the local debug
keystore so they are directly installable; production signing is added later.

```powershell
adb install -r examples/m0_surface/android/app/build/outputs/apk/release/app-arm64-v8a-release.apk
adb shell monkey -p com.mindpalace.m0 -c android.intent.category.LAUNCHER 1
```

Use `app-x86_64-release.apk` for an emulator.

## Verify

```powershell
pwsh scripts/verify-16kb.ps1
```

The script checks every `LOAD` segment of both shared libraries with
`llvm-readelf -lW` and fails unless it reports `Align 0x4000`. It also runs
`zipalign -c -P 16 4` on each release APK and enforces a strict `< 5 MB` ceiling
per APK.

Lifecycle stress test:

```powershell
pwsh scripts/stress-lock-unlock.ps1 -Cycles 50 `
  -Apk examples/m0_surface/android/app/build/outputs/apk/release/app-x86_64-release.apk
```

The script records the PID, toggles the power key 50 times, wakes the device and
dismisses the keyguard each cycle, and fails if the process dies or logcat
contains a fatal exception. Every cycle destroys and recreates the native window
surface while the process, `wgpu::Device` and `wgpu::Queue` stay alive.

## Tests

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all -- --check
cargo ndk -t arm64-v8a -t x86_64 check -p m0_surface
```

## Measured M1 output

| Check | Result |
| :--- | ---: |
| `mp sim` 600 ticks, seed 42 | `04f1d8d81584f121` |
| `mp sim` mean tick time | ~0.5 ms |
| `mp sim --dump-state` (SHA-256) | `3C880Dâ€¦51B9A11`, byte-identical across runs |
| `mp snap` 1080Ã—2400 PNG | 35,916 B, valid RGB output |
| `mp doctor --json` | GPU adapter present |

The M0 Android artifacts remain 3.7 MB (arm64-v8a) and 4.2 MB (x86_64), with all
`LOAD` segments at `Align 0x4000` and both APKs strictly under 5 MB.

## License

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT License ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project shall be dual-licensed as above, without any
additional terms or conditions.