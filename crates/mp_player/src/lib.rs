//! `mp_player` — the Android `cdylib` that runs a data-only project.
//!
//! Thin entry-point crate: the host itself lives in [`mp_player_host`] so a
//! `--template rust` project can depend on it as an ordinary library. This
//! crate is `cdylib`-only, which keeps the workspace Fat LTO profile effective
//! for the Android library.

#[cfg(target_os = "android")]
// SAFETY: `android-activity`'s GameActivity glue looks up the unmangled
// `android_main` symbol with the `fn(AndroidApp)` ABI.
#[unsafe(no_mangle)]
fn android_main(app: mp_android::AndroidApp) {
    mp_android::init_logging();
    let game = mp_player_host::PlayerHost::new(&app);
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
