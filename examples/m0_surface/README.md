# M0 — Lifecycle-Proof Android Surface

This example is the M0 acceptance test for MindPalace. It draws a smoothly
cycling colour through a lazily-created `wgpu` device and deliberately survives
the Android window lifecycle: lock/unlock, rotation, split screen, Home, and
low-memory events. The device is never rebuilt when only the window changes.

## Layout

```
examples/m0_surface/
  src/lib.rs                 android_main entry point (cdylib -> libm0_surface.so)
  src/game.rs                M0Game: cycles hue, no gameplay
  android/
    settings.gradle.kts      AGP 9.1.1 + Gradle 9.3.1
    app/build.gradle.kts     minSdk 27, targetSdk 36, NDK 28.2.13676358
    app/src/main/AndroidManifest.xml
    app/src/main/java/com/mindpalace/m0/MainActivity.java
    app/src/main/res/values*/themes.xml
crates/mp_render             lazy GpuContext + SurfaceState, frame handling
crates/mp_platform           LifecycleEvent, SafeAreaInsets, EngineShim
crates/mp_android            GameActivity event pump, android_main host
```

## Requirements

- Rust 1.96+ with `aarch64-linux-android` and `x86_64-linux-android` targets
- `cargo-ndk` 4.1+
- Android SDK platform 36, NDK `28.2.13676358`
- JDK 17+ (JDK 25 is what M0 was verified with)
- Gradle 9.3.1 (the wrapper downloads it; the distribution is already cached)

Set `JAVA_HOME` to a JDK and make sure `local.properties` has `sdk.dir`.
`ANDROID_NDK_HOME` is optional: the Gradle task falls back to
`<sdk.dir>/ndk/28.2.13676358`.

## Build

```powershell
cd examples/m0_surface/android
$env:JAVA_HOME = "<path-to-jdk>"
.\gradlew.bat :app:assembleRelease --no-daemon
```

`preBuild` runs:

```powershell
cargo ndk -t arm64-v8a -t x86_64 `
  -o examples/m0_surface/android/app/src/main/jniLibs `
  build --release -p m0_surface
```

Output (per-ABI splits, because a universal APK would carry two native
libraries and exceed the size budget):

```
app/build/outputs/apk/release/app-arm64-v8a-release.apk
app/build/outputs/apk/release/app-x86_64-release.apk
```

Release builds are signed with the local debug keystore so they are directly
installable. That is an M0 convenience; M3 replaces it with the upload key.

## Verify

```powershell
pwsh scripts/verify-16kb.ps1
```

The script runs the NDK's `llvm-readelf -lW` against **both** `libm0_surface.so`
files and fails unless every `LOAD` segment reports `Align 0x4000`. It also runs
`zipalign -c -P 16 4` on every release APK, reports the stripped `.so` sizes,
the per-ABI APK sizes, and enforces the strict `< 5 MB` ceiling per APK.

## Run

```powershell
adb install -r examples/m0_surface/android/app/build/outputs/apk/release/app-arm64-v8a-release.apk
# emulator:
# adb install -r examples/m0_surface/android/app/build/outputs/apk/release/app-x86_64-release.apk
adb shell monkey -p com.mindpalace.m0 -c android.intent.category.LAUNCHER 1
```

## Stress test (50× lock/unlock)

```powershell
pwsh scripts/stress-lock-unlock.ps1 -Cycles 50 `
  -Apk examples/m0_surface/android/app/build/outputs/apk/release/app-x86_64-release.apk
```

The script records the PID, toggles `KEYCODE_POWER` 50 times, wakes and
dismisses the keyguard each cycle, and fails if the process dies or logcat
contains a `FATAL EXCEPTION`. Every cycle destroys and recreates the native
window surface while the process, `wgpu::Device`, and `wgpu::Queue` stay alive.

### Verified result (2026-12-05)

AVD `Medium_Phone_API_36.1` (API 36.1, x86_64, Google Play image), headless,
`-gpu auto`, `app-x86_64-release.apk`:

```
cycles attempted : 50
pid before/after : 2542 / 2542
STRESS PASSED: 50 lock/unlock cycles survived
```

The log shows `surface terminated; device retained` on every pause followed by
`surface initialised 1080x2400 format=Rgba8UnormSrgb` on every resume, and the
frame counter kept advancing (frame 6000 by the end). A screenshot taken after
the run showed the full-screen hue-cycled clear colour, so frames were actually
presented, not just acquired.

## Measured M0 release output (Windows host, Rust 1.96, NDK 28.2)

| Artifact | Size |
| :--- | ---: |
| `libm0_surface.so` (arm64-v8a, stripped) | 3,103,824 B (2.96 MiB) |
| `libm0_surface.so` (x86_64, stripped) | 3,567,664 B (3.40 MiB) |
| `app-arm64-v8a-release.apk` | 3,730,725 B (3.56 MiB) |
| `app-x86_64-release.apk` | 4,194,562 B (4.00 MiB) |

Both APKs are strictly under 5 MB, all `LOAD` segments are `Align 0x4000`,
and `zipalign -c -P 16 4` passes. A universal APK is deliberately not produced:
it would be ~6.96 MiB and fail the ceiling.

## Lifecycle contract proven here

| Android event | Renderer action |
| :--- | :--- |
| `InitWindow` | create `Surface`, lazily create adapter/device with `compatible_surface`, query caps, configure |
| `TerminateWindow` | drop `Surface` + swapchain, **keep device/queue** |
| `WindowResized` / `ConfigChanged` | reconfigure swapchain size |
| `Pause` | stop update/render; keep device |
| `Resume` | restart frame clock, keep screen on |
| frame `Outdated` | re-query caps and reconfigure in place |
| frame `Lost` | drop surface, rebuild from current `NativeWindow` |
| frame `Timeout` / `Occluded` | skip frame, no error |

`GpuContext` is created with the guard-rail limits:

```rust
wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
```

Capabilities are re-queried on every surface rebuild because a new native
window can expose a different format/present-mode set.

Windows are wrapped in a `SurfaceWindow` that supplies both handle traits:
`ndk::NativeWindow` has the window pointer, and `DisplayHandle::android()` is a
zero-sized token. Without it, `wgpu-core` fails fast with
`MissingDisplayHandle` — the instance is deliberately created before any window
exists, so it cannot carry a display handle itself. Verified on the API 36
emulator.

## Notes locked by the architecture plan

- `QuadInstance` (M1+) is uploaded as a **vertex instance buffer** and expanded
  with `@builtin(vertex_index)` (6 vertices per quad), never a storage buffer,
  so GLES3 devices without storage-buffer support work.
- `EngineShim::dispatch()` routes Ads, Billing, and GPGS through
  `activity.runOnUiThread { ... }`; the game thread never calls an Android SDK
  object directly. M0 proves the JNI-thread hop with
  `AndroidPlatform::dispatch`.
- No C++ Prefab Gradle glue: `android-activity`'s `game-activity` feature
  compiles the vendored GDK glue directly with `cc` + the NDK.
