# Star Sweeper — M2 Part 2 arcade example

A deterministic 1080×2400 portrait auto-fire asteroid shooter. The library is a
`cdylib`-only Android target so workspace Fat LTO applies without stripping the
`GameActivity` JNI entry points. `src/main.rs` compiles the same gameplay modules
at its crate root and provides the static `mp_runner` host used by `mp sim`,
`mp snap`, and `mp preview`.

## Controls and deterministic rules

- Drag in the lower steering zone to move the ship. Simulation bounds are fixed
  (`PLAYER_MIN_Y = 1660`, `PLAYER_MAX_Y = 2220`) so device safe-area insets
  never alter gameplay determinism.
- Guns fire automatically every 11 fixed ticks.
- Pulse (screen-clearing bomb) triggers on release of a quick stationary tap,
  a second finger while dragging, or desktop right-click / non-repeat Space.
  Taps must stay within 24 px and 15 ticks; a drag never pulses. Cooldown: 240
  ticks (four seconds).
- Asteroids use the seeded runtime RNG for position, drift, size, speed, and HP.
  Bullet kills score 100; pulse kills score 25 each.
- The ship starts with 5 HP. A collision costs 1 HP and grants 120 invulnerable
  ticks. At 0 HP, tap to restart with the original RNG state.
- Dynamic HUD strings change only when score/HP/game-over changes, with
  pre-allocated fixed pools (`MAX_BULLETS = 96`, `MAX_ASTEROIDS = 48`, and 1
  reusable `Pulse`) toggled in place for zero steady-state allocations.
- Shot, impact, explosion, pulse, and game-over SFX are generated once as stereo
  48 kHz `Box<[f32]>` clips. Gameplay sends lock-free commands to `mp_audio`.

## Runtime registration order

`StarSweeper` registers serializable custom components and these fixed systems:

1. `PreUpdate`: attach custom state to named scene entities independently.
2. `Update`: input/restart; fire/spawn; movement; collisions.
3. `PostUpdate`: expiry/offscreen cleanup and dirty HUD presentation.

The host constructs the app with `GameApp::from_scene_with_source_and_plugin`.
Only initial scene atlas/font references are loaded, so dynamically spawned
sprites reuse those exact keys. Touch coordinates are logical 1080×2400 canvas
coordinates. Android HUD placement (safe-area top/bottom padding and horizontal
inset adjustments) is computed through `taffy` without affecting simulation
bounds.

## Asset paths

There is a single canonical scene and asset directory:

- Authoring & APK scene: `scenes/game.scene.json`, using
  `../assets/textures/star_sweeper.atlas.json` and
  `../assets/fonts/silkscreen.msdf.json`.
- Code references reuse the exact canonical path
  (`ATLAS_REFERENCE = "../assets/textures/star_sweeper.atlas.json"`).

Gradle's `syncGameAssets` (`SyncGameAssetsTask` in `android/app/build.gradle.kts`)
packages `scenes/game.scene.json` into `scenes/game.scene.json` and
`assets/{textures,fonts}/` into `assets/{textures,fonts}/` inside the APK,
excluding raw `*.png`, `*.ttf`, `*.frames.json`, and `test-input.json` while
keeping `fonts/OFL.txt`. Android's `AAssetManager` normalizes
`scenes/game.scene.json` + `../assets/...` to `assets/...`, so Host and Android
run from the exact same files and produce identical state hashes. Raw `.rgba`
and JSON metadata are checked in; Android never decodes PNG or TTF/OTF. There is
no separate copy under `android/app/src/main/assets/` or `assets/scenes/`.

## Rebuild assets

Run from the repository root. No Python packages are needed. The baked files
are already present, so baking is not part of normal Rust/Android builds.

```powershell
python examples/m2_arcade/asset_source/generate_atlas.py

cargo run -p mindpalace-cli -- bake atlas `
  examples/m2_arcade/assets/textures/star_sweeper.png `
  --out examples/m2_arcade/assets/textures/star_sweeper `
  --frames examples/m2_arcade/assets/textures/star_sweeper.frames.json

cargo run -p mindpalace-cli -- bake font `
  examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf `
  --out examples/m2_arcade/assets/fonts/silkscreen `
  --size 48 --px-range 4 --charset ascii
```

After editing `scenes/game.scene.json` or rebaking files under `assets/{textures,fonts}`,
the next Android Gradle build automatically syncs them via `syncGameAssets`.
Keep all references at `../assets/textures/...` and `../assets/fonts/...`.
The atlas generator emits a 16 px gap below the ship frame so linear filtering
cannot blend ship art into the panel's cyan border.

### Asset inventory and licenses

- `asset_source/generate_atlas.py`: original deterministic supersampled PNG
  generator using only Python's standard library. Frames: `ship`, `asteroid`,
  `bullet`, `panel`. Original artwork/code: MIT OR Apache-2.0.
- `assets/textures/star_sweeper.atlas.rgba` + `.atlas.json`: baked 384×240 atlas.
- `assets/fonts/Silkscreen-Regular.ttf`: Silkscreen Regular by the Silkscreen
  Project Authors (Google Fonts), **SIL Open Font License 1.1**. The unmodified
  license is `assets/fonts/OFL.txt` and is packaged on Android.
- `assets/fonts/silkscreen.msdf.rgba` + `.msdf.json`: 94 ASCII glyphs baked at
  48 px with range 4. The optional `.msdf.png` is host-only and not packaged.
- `test-input.json`: deterministic drag, steering, and pulse replay.

## Host verification

```powershell
cargo test -p m2_arcade
cargo run -p mindpalace-cli -- validate examples/m2_arcade

cargo run -p mindpalace-cli -- sim --ticks 600 --seed 42 `
  --input examples/m2_arcade/test-input.json --json examples/m2_arcade
# Repeat: state_hash must be ed1947465865795a (174 entities) both times.

cargo run -p mindpalace-cli -- snap `
  --scene examples/m2_arcade/scenes/game.scene.json `
  --tick 600 --seed 42 --out m2-snap.png --width 1080 --height 2400 --json
```

Unit and integration tests (`src/tests.rs` and `tests/zero_allocation.rs`)
cover 1,800-tick replay equality, pulse score/cooldown, drag-vs-tap,
hold-vs-tap, pulse canvas clamping, restart/RNG reset, procedural clip
validity, and 600-tick steady-state zero-allocation gameplay + `quads_into`. The
workspace also contains independent zero-allocation tests for `mp_audio`,
`mp_render_2d`, and `mp_runtime`.

## Android release build

The Gradle project uses **AGP 9.1.1**, **Gradle 9.3.1**, Java 17, **minSdk 27**,
**target/compileSdk 36**, and NDK **28.2.13676358**. It emits arm64-v8a and
x86_64 splits only, disables Prefab, and packages uncompressed page-aligned
native libraries for 16 KB devices. `preBuild` invokes `cargo ndk --platform 27`
for the `cdylib` only, and AGP variant wiring attaches `syncGameAssets`.

```powershell
cd examples/m2_arcade/android
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\28.2.13676358"
.\gradlew.bat assembleRelease

cd ../../..
powershell -NoProfile -ExecutionPolicy Bypass `
  -File scripts/verify-16kb.ps1 -Example m2_arcade
cargo tree -p m2_arcade --target aarch64-linux-android
```

Outputs:

- `android/app/build/outputs/apk/release/app-arm64-v8a-release.apk`
- `android/app/build/outputs/apk/release/app-x86_64-release.apk`

The arm64 APK must be strictly below **5,000,000 B** and **5.0 MiB**. Both ABIs
must pass `llvm-readelf` LOAD alignment (0x4000) and `zipalign -c -P 16 4`, and
both `.so` files must export `android_main` and
`Java_com_google_androidgamesdk_GameActivity_initializeNativeCode` as
`GLOBAL DEFAULT`. The Android dependency tree must contain none of `fdsm`,
`image`, `cpal`, `schemars`, `winit`, `clap`, `png`, `notify`, or `mp_tools`.

### Android launch gate

`scripts/verify-android-launch.ps1` installs a split, suppresses system ANR
dialogs, verifies the process/activity survive, checks for fatal logcat
signatures, validates a non-blank gameplay screenshot, then injects a swipe and
requires the ship centroid to move at least 80 canvas px:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File scripts/verify-android-launch.ps1 `
  -Apk examples/m2_arcade/android/app/build/outputs/apk/release/app-arm64-v8a-release.apk `
  -Serial <device-serial>
```

For the API 36.1 x86_64 AVD use `app-x86_64-release.apk`. Start the AVD with
`-gpu host` (hardware GPU): the emulator's SwiftShader Vulkan swapchain can
stall after the first presented frame, which looks like a frozen game even
though the app is healthy.
