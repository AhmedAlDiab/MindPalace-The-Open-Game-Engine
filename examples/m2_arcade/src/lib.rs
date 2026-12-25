//! Star Sweeper, a deterministic portrait auto-fire arcade shooter.
//!
//! The Android host constructs [`mp_runtime::GameApp`] with [`StarSweeper`] and
//! `scenes/game.scene.json`. This crate intentionally contains no platform or
//! renderer dependencies and is therefore testable on any host.
//!
//! `[lib]` is a `cdylib` only so workspace Fat LTO applies to the Android
//! library without stripping the `GameActivity` JNI entry points. The host
//! binary in `src/main.rs` compiles the same modules directly.

pub mod audio;
pub mod components;
pub mod systems;

mod plugin;

#[cfg(target_os = "android")]
mod android_host;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web;

#[cfg(test)]
mod tests;

pub use plugin::StarSweeper;

#[cfg(target_os = "android")]
// SAFETY: `android-activity`'s GameActivity native glue looks up the unmangled
// `android_main` symbol with the `fn(AndroidApp)` ABI.
#[unsafe(no_mangle)]
fn android_main(app: mp_android::AndroidApp) {
    // Install the tag/level logger before any asset or audio startup logs so
    // the first failure is visible in logcat instead of being dropped.
    mp_android::init_logging();
    let game = android_host::AndroidStarSweeper::new(&app);
    mp_android::run(app, game);
}

#[cfg(target_os = "android")]
// SAFETY: `android-activity` looks up `android_on_create` from the cdylib
// root via `dlsym`; keeping the symbol in this crate root prevents
// `--gc-sections` + Fat LTO from stripping it out of an rlib dependency.
#[unsafe(no_mangle)]
pub fn android_on_create(state: &mp_android::OnCreateState) {
    mp_android::init_logging();
    mp_android::on_create(state);
}
