//! Platform-agnostic lifecycle and service seams.
//!
//! The renderer deliberately knows nothing about Android. This crate is the
//! single place where "the surface was destroyed" or "the process was paused"
//! is expressed, so the renderer and the game loop can be driven identically
//! on a desktop preview and on a `GameActivity`.
//!
//! The Android adapter lives in `mp_android`; this crate only defines the
//! vocabulary.

pub mod lifecycle;
pub mod services;

pub use lifecycle::{LifecycleEvent, SafeAreaInsets};
pub use services::{EngineShim, NoopPlatform, PlatformServices, UiCommand, UiDispatcher};
