//! Android host built on `android-activity`'s `GameActivity` backend.
//!
//! The game itself only implements [`Game`]; everything about
//! `InitWindow`/`TerminateWindow` ordering, surface recreation and pause states
//! lives here. That is the whole point of M0: prove the lifecycle once so no
//! later system has to think about it.

mod game;

#[cfg(target_os = "android")]
mod android;

#[cfg(not(target_os = "android"))]
mod desktop;

pub use game::Game;

#[cfg(target_os = "android")]
pub use android::{AndroidPlatform, run};

#[cfg(target_os = "android")]
pub use android_activity::AndroidApp;

#[cfg(not(target_os = "android"))]
pub use desktop::{DesktopApp, DesktopPlatform, run};
