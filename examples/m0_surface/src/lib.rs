//! M0: prove the Android surface lifecycle by cycling a clear colour.
//!
//! Build for Android with:
//! `cargo ndk -t arm64-v8a -t x86_64 -o android/app/src/main/jniLibs build --release -p m0_surface`
//!
//! Lock/unlock, rotation, split screen and the home button all destroy and
//! recreate the surface while this keeps running. If the colour resumes
//! smoothly without a crash or a black frame, the lifecycle is correct.

#[cfg(target_os = "android")]
mod game;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: mp_android::AndroidApp) {
    mp_android::run(app, game::M0Game::new());
}
