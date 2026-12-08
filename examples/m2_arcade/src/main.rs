//! Static Star Sweeper host binary used by `mp sim`, `snap`, and `preview`.
//!
//! The library target is `cdylib`-only for Android Fat LTO, so this binary
//! compiles the shared gameplay modules directly instead of linking an `rlib`.
//! On Android the binary is a stub; only the `cdylib` is packaged.

#[cfg(not(target_os = "android"))]
#[path = "audio.rs"]
mod audio;
#[cfg(not(target_os = "android"))]
#[path = "components.rs"]
mod components;
#[cfg(not(target_os = "android"))]
#[path = "plugin.rs"]
mod plugin;
#[cfg(not(target_os = "android"))]
#[path = "systems.rs"]
mod systems;

#[cfg(not(target_os = "android"))]
fn main() -> std::process::ExitCode {
    mp_runner::host::run::<plugin::StarSweeper>()
}

#[cfg(target_os = "android")]
fn main() {}
