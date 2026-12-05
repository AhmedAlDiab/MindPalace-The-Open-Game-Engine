# MindPalace

MindPalace is an open, AI-agent-first 2D game engine for Android and desktop.
It pairs a deterministic fixed-timestep runtime with a tiny, size-focused Rust
core, so the same game logic can be validated headlessly, previewed on a
workstation, and shipped in a small mobile binary.

**Status: M0 complete.** The M0 proof boots a `wgpu` device, presents a
lifecycle-proof Android surface, survives lock/unlock, rotation, split-screen
and low-memory events without rebuilding the device, and produces 16 KB-aligned
arm64 and x86_64 release APKs under the 5 MB budget.

## Repository layout

| Path | Purpose |
| :--- | :--- |
| `crates/mp_core` | Deterministic RNG, stable IDs, fixed-timestep timing, colors |
| `crates/mp_platform` | Lifecycle vocabulary and platform service seams |
| `crates/mp_render` | Lazy `wgpu` device + Android surface lifecycle |
| `crates/mp_android` | `GameActivity` event pump, JNI host, desktop stub |
| `crates/mp_audio` | Audio mixer scaffolding |
| `examples/m0_surface` | M0 acceptance app: lifecycle-proof cycling surface |
| `scripts/verify-16kb.ps1` | 16 KB alignment, APK size and `zipalign` gate |
| `scripts/stress-lock-unlock.ps1` | 50-cycle lock/unlock lifecycle stress test |

Detailed architecture notes live in the private development repository.

## Requirements

- Rust 1.85+ (M0 was verified with 1.96)
- `rustup target add aarch64-linux-android x86_64-linux-android`
- `cargo-ndk` 4.1+
- Android SDK platform 36 and NDK `28.2.13676358`
- JDK 17+ (M0 was verified with JDK 25)
- Gradle 9.3.1 (the wrapper downloads it)

Set `JAVA_HOME` to a JDK, and make sure `examples/m0_surface/android/local.properties`
contains `sdk.dir`. `ANDROID_NDK_HOME` is optional: the Gradle task falls back to
`<sdk.dir>/ndk/28.2.13676358`.

## Build the M0 APK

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

Release builds are signed with the local debug keystore so they are directly
installable. This is a development convenience; production signing is added
later.

## Install and run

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
cargo ndk -t arm64-v8a -t x86_64 check -p m0_surface
```

## Measured M0 release output

| Artifact | Size |
| :--- | ---: |
| `libm0_surface.so` (arm64-v8a, stripped) | 3,103,824 B (2.96 MiB) |
| `libm0_surface.so` (x86_64, stripped) | 3,567,664 B (3.40 MiB) |
| `app-arm64-v8a-release.apk` | 3,730,725 B (3.56 MiB) |
| `app-x86_64-release.apk` | 4,194,562 B (4.00 MiB) |

All `LOAD` segments report `Align 0x4000`, `zipalign -c -P 16 4` passes, and both
APKs are strictly under 5 MB.

## License

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT License ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project shall be dual-licensed as above, without any
additional terms or conditions.