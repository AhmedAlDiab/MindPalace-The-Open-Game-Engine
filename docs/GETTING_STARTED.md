# Getting Started

## Verified toolchain

| Component | Version / config (verified 2026-12-11) |
|---|---|
| Rust | `1.96+` (workspace `rust-version = "1.96.0"`; CI checks the minimum `1.96.0` and runs the full suite on `1.100.1`) |
| `cargo-ndk` | `4.1.2` |
| Android SDK | `compileSdk 36`, `targetSdk 36`, `minSdk 27` |
| Android NDK | `28.2.13676358` (used via `cargo ndk --platform 27`) |
| Gradle / AGP | Gradle `9.3.1` (wrapper-downloaded), AGP `9.1.1` |
| Java | JDK 21 (`JAVA_HOME` must point at it) |
| GPU stack | `wgpu 31.0.0` (Vulkan on Android/desktop, GLES3-safe limits) |

## Host setup

Building `mp_cli` from source requires a C++17 host compiler (`g++`, `clang++` or MSVC).

```powershell
rustup toolchain install stable
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
# Android SDK + NDK 28.2.13676358 installed; write sdk.dir=... into a local
# local.properties next to an example's android/ directory (git-ignored).
# Set $env:JAVA_HOME to a JDK 21 installation.
```

On a Debian or Ubuntu host, install `libasound2-dev` and `pkg-config` first for
Linux `cpal`/`alsa-sys` (the ALSA backend), e.g.
`sudo apt-get install libasound2-dev pkg-config`. On headless Linux, also install
`mesa-vulkan-drivers`: `mp bench` and `mp snap` need the Lavapipe software Vulkan
driver on runners without a GPU.

On Fedora or Nobara, install `alsa-lib-devel` and `pkgconf-pkg-config`
(`sudo dnf install alsa-lib-devel pkgconf-pkg-config`). Headless Vulkan also
needs `mesa-vulkan-drivers`.

For standalone installation without cloning the engine, use `scripts/install.sh`
(POSIX), `scripts/install.ps1` (Windows), or `cargo install mindpalace-cli --locked`.
Prebuilt Linux `x86_64` `mp` binaries are built on Ubuntu 22.04 and target
`glibc >= 2.35` (Ubuntu 22.04+, Debian 12+, and modern Linux distributions).
For an optional faster first CLI build from a checkout, run
`cargo build --profile fast -p mindpalace-cli --bin mp --locked` and invoke
`target/fast/mp` directly; it is not auto-installed. The existing
`cargo install --path crates/mp_cli --locked --force` workflow remains available,
and shipping Android releases keep the unchanged size-optimized `release`
profile.

`mp doctor` discovers the highest numeric installed NDK under
`$ANDROID_HOME/ndk` (or `$ANDROID_SDK_ROOT/ndk`) when no explicit
`ANDROID_NDK_HOME` / `ANDROID_NDK_ROOT` is set.

## First checks

```powershell
cargo test --workspace --locked
cargo run -p mindpalace-cli -- doctor                                 # toolchain + GPU adapter
cargo run -p mindpalace-cli -- doctor --json                          # machine-readable

# Run the 18 release suites (18/18 suites, 31/31 tests) that measure Rust heap allocations after warm-up.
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

# Run the 24/24 determinism matrix (6 locked hashes across Rust 1.96.0/1.100.1 × debug/release).
bash scripts/verify-determinism-matrix.sh
```

**Track 1 Wave 1B** passed **1,519 debug** and **1,518 release** workspace tests
on Rust `1.96.0`, and **1,519 debug** tests on Rust `1.100.1` (no full release
workspace run on that compiler). Current verification runs **31 release tests
across 18/18 zero-allocation suites** on each compiler (`36/36` suite runs) with
zero Rust heap allocations after warm-up — covering `mp_core/zero_allocation_3d`,
`mp_render/zero_allocation`, `mp_render_3d/zero_allocation_phase3a`,
`ui_capacity_zero_alloc`, `verb_allocations`, graphics-resource reuse, UI Image
drawing, physics, mobile-kit helpers, grid paths, Luau scripting, and camera,
hierarchy, time and pool updates — plus the **24/24 determinism matrix** across
all 6 locked hashes (`ed1947465865795a`, `f55156021c8928ca`, `04f1d8d81584f121`,
`fa0e4d70d541df7e`, `a323325b725f8342`, `9e9b590658d43904`).

**Historical M11.3 results** recorded **637 passed, 0 failed** across the
locked host workspace. Separately, 16 CPU tests covering camera, game feel,
hierarchy, pooling, allocation and portable rotation passed on an x86_64
API 36.1 AVD.

## Scaffold, simulate, preview

Choose a name that produces a valid Android package ID. For example, use
`Classic` instead of `class`, a reserved Java keyword. `mp new` checks the
derived ID before creating project files.

```powershell
cargo run -p mindpalace-cli -- new my-game --name "My Game" --template 2d-arcade
cargo run -p mindpalace-cli -- new my-game-rs --name "My Game" --template rust   # custom Rust systems
cargo run -p mindpalace-cli -- validate my-game
cargo run -p mindpalace-cli -- sim my-game --ticks 600 --seed 42 --expect 04f1d8d81584f121 --json
cargo run -p mindpalace-cli -- snap --scene my-game/scenes/main.scene.json --tick 0 --out frame.png
cargo run -p mindpalace-cli -- preview my-game                        # live desktop preview
cargo run -p mindpalace-cli -- preview my-game --phone-frame           # 9:20 phone viewport
cargo run -p mindpalace-cli -- preview my-game --shader my-game/shaders/quad.wgsl
```

The desktop preview runs at a fixed 60 Hz. Saving the scene JSON reloads it
live (component-preserving diff); `--shader` additionally watches a WGSL file.
Invalid JSON/WGSL is reported on the console while the last valid frame stays
on screen.

## Building Android APKs / AABs

`mp new` writes a complete `android/` Gradle shell (Gradle wrapper included),
so a fresh project builds with one command:

```powershell
cargo run -p mindpalace-cli --release -- build android --release --allow-debug-signing --json my-game
```

Release builds without a configured release keystore fail closed (exit 4,
`error_class: "signing"`) unless `--allow-debug-signing` is passed for local
verification.

Each example also ships a project-local Gradle shell (`examples/<name>/android/`):

```powershell
cargo run -p mindpalace-cli --release -- build android --release --apk --allow-debug-signing examples/m2_arcade
cargo run -p mindpalace-cli --release -- build android --release --aab --allow-debug-signing examples/m2_arcade   # also emits app-release.aab
cargo run -p mindpalace-cli --release -- build android --release --apk --allow-debug-signing --json examples/m2_arcade  # pure JSON on stdout
```

Artifacts land in `examples/<name>/android/app/build/outputs/`:

- `apk/release/app-arm64-v8a-release.apk` — install on a physical device:
  `adb install -r <path>` (the example shells have no release keystore, so
  `--allow-debug-signing` signs with the local debug key — never upload such an
  artifact).
- `apk/release/app-x86_64-release.apk` — for emulators (`-gpu host`).
- `bundle/release/app-release.aab` — Play Store bundle.

A release build without a release keystore fails closed (exit 4,
`error_class: "signing"`); `--allow-debug-signing` is the local-check opt-in.
Release builds automatically run the 16 KB ELF alignment + `zipalign` checks
and fail with exit `4` if the requested base `arm64-v8a` APK is missing or
fails the `< 5,000,000 B (~4.77 MiB)` ceiling. The CLI clears the requested variant's
previous artifacts before packaging.

The M11.1 Star Sweeper base arm64 release APK measured **4,511,490 B**
(4.30 MiB) with `size_gate.passed` and `16kb.passed` both true. A fresh x86_64
API 36.1 AVD passed launch, gameplay, swipe, encrypted storage and Back checks;
the task-started AVDs were shut down and the temporary AVD was deleted.

## Building Web bundles (Phase A & B)

Install the `wasm32-unknown-unknown` target and the exact `wasm-bindgen-cli`
version pinned in `Cargo.lock` (`0.2.130`). For **scripted Luau web builds**
(`features.scripting = true`, `mp new --template luau`), also install
`wasi-sdk` 34+ (prebuilt C++ exceptions sysroot) and export `WASI_SDK_PATH`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
mp doctor --web examples/m2_arcade --json
mp build web --release --json examples/m2_arcade
mp build web --release --json examples/m4_hybrid_3d
```

Bundles are written atomically to `<project>/dist/web/` for scriptless projects
(zero Luau overhead) and opt-in Luau-scripted projects (`scripts/**/*.luau`
staged project-relative with `mp_web.json` `scripting: true` and
`script_entry`) with no ads, billing, or Play Games features enabled. Serve over
local loopback HTTP (never `file://`):

```sh
mp preview examples/m2_arcade --port 8080
```

Then open `http://127.0.0.1:8080/` in a WebGPU- or WebGL2-capable browser.

## Troubleshooting

- **Windows desktop preview pauses while dragging the title bar / resizing.**
  The Win32 modal loop blocks the render thread during the drag; the
  `FixedClock` clamps the accumulated time on recovery, so the simulation
  never jumps. This is expected OS behavior, not a bug.
- **Android emulator shows a black screen or crashes in wgpu.** Boot the AVD
  with `-gpu host` (host GPU Vulkan passthrough), e.g.
  `emulator -avd <name> -gpu host`, and install the `x86_64` APK.
- **`cargo ndk` cannot find the NDK.** Set `ANDROID_NDK_HOME` or rely on the
  Gradle fallback `<sdk.dir>/ndk/28.2.13676358`.
- **`mp build android` hangs after BUILD SUCCESSFUL.** The CLI already passes
  `--no-daemon` to Gradle; if you invoke `gradlew` manually, do the same.

## Linux Desktop & Headless Prerequisites

On Debian/Ubuntu-based hosts, install the native audio, input, and Vulkan
libraries plus the Rust formatting/lint components:

```sh
sudo apt-get install -y libasound2-dev libxkbcommon-x11-0 mesa-vulkan-drivers libvulkan1
rustup component add rustfmt clippy
```

For memory-constrained sandboxes (around 2 GB RAM), serialize builds with
`CARGO_BUILD_JOBS=1` (or `-j 1`), pass `--test-threads=1` to `cargo test`, and
point `TMPDIR` at a writable directory with enough space for compiler scratch
files. For headless CI without audio hardware, build the CLI with
`--no-default-features` to drop ALSA/CPAL dependencies.
