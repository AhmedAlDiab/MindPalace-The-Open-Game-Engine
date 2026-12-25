//! M4 hybrid 3D: a lit, depth-tested cube with a 2D MSDF/SDF HUD overlay.
//!
//! `[lib]` is a `cdylib` only so workspace Fat LTO applies to the Android
//! library; the host snapshot binary in `src/main.rs` compiles the shared
//! modules directly.

pub mod scene;

#[cfg(target_os = "android")]
mod android_host;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
pub mod snapshot;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web;

#[cfg(target_os = "android")]
// SAFETY: `android-activity`'s GameActivity native glue looks up the unmangled
// `android_main` symbol with the `fn(AndroidApp)` ABI.
#[unsafe(no_mangle)]
fn android_main(app: mp_android::AndroidApp) {
    mp_android::init_logging();
    let game = android_host::Hybrid3DHost::new(&app);
    mp_android::run(app, game);
}

#[cfg(target_os = "android")]
// SAFETY: `android-activity` resolves `android_on_create` from the cdylib root
// with `dlsym`; it must live here so `--gc-sections` + Fat LTO keep it.
#[unsafe(no_mangle)]
pub fn android_on_create(state: &mp_android::OnCreateState) {
    mp_android::init_logging();
    mp_android::on_create(state);
}
