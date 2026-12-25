//! Static Star Sweeper host binary used by `mp sim`, `snap`, and `preview`.
//!
//! The library target is `cdylib`-only for Android Fat LTO, so this binary
//! compiles the shared gameplay modules directly instead of linking an `rlib`.
//! On Android and wasm the binary is a stub; only native hosts run `mp_runner`.

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "audio.rs"]
mod audio;
#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "components.rs"]
mod components;
#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "plugin.rs"]
mod plugin;
#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "systems.rs"]
mod systems;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn main() -> std::process::ExitCode {
    mp_runner::host::run::<plugin::StarSweeper>()
}

#[cfg(target_os = "android")]
fn main() {}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn main() {}
