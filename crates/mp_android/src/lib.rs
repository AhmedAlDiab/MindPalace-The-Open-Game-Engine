//! Android host built on `android-activity`'s `GameActivity` backend.
//!
//! The game itself only implements [`Game`]; everything about
//! `InitWindow`/`TerminateWindow` ordering, surface recreation and pause states
//! lives here. That is the whole point of M0: prove the lifecycle once so no
//! later system has to think about it.
//!
//! Primary types: [`Game`], and on Android `AndroidPlatform`,
//! `AndroidAssetSource`, `AndroidApp`, `OnCreateState`, `run`, `on_create`,
//! `init_logging`, `dropped_events`, `dropped_storage_events`, and
//! `rejected_payloads`. On non-Android hosts [`DesktopApp`],
//! [`DesktopPlatform`], and [`run`] provide a stand-in lifecycle loop.
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

mod game;

#[cfg(all(feature = "admob", feature = "levelplay"))]
compile_error!("enable only one ad provider: `admob` XOR `levelplay`");

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod assets;
#[cfg(target_os = "android")]
mod jni;
// Payload builders are used by the Android dispatcher; on host builds only the
// unit tests exercise them.
#[allow(dead_code)]
mod services;
// Non-droppable signal latch: used by the Android dispatcher and its tests.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod focus;
#[cfg(any(test, target_os = "android"))]
mod router;

#[cfg(not(target_os = "android"))]
mod desktop;

pub use game::Game;

#[cfg(target_os = "android")]
pub use android::{AndroidPlatform, init_logging, run};
#[cfg(target_os = "android")]
pub use assets::AndroidAssetSource;
#[cfg(target_os = "android")]
pub use jni::{dropped_events, dropped_storage_events, on_create, rejected_payloads};
#[cfg(any(test, target_os = "android"))]
mod session;

#[cfg(target_os = "android")]
pub use android_activity::{AndroidApp, OnCreateState};

#[cfg(not(target_os = "android"))]
pub use desktop::{DesktopApp, DesktopPlatform, run};
#[cfg(any(target_os = "android", test))]
mod asset_read;
