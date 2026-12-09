//! Platform-agnostic lifecycle and service seams.
//!
//! The renderer deliberately knows nothing about Android. This crate is the
//! single place where "the surface was destroyed" or "the process was paused"
//! is expressed, so the renderer and the game loop can be driven identically
//! on a desktop preview and on a `GameActivity`.
//!
//! The Android adapter lives in `mp_android`; this crate only defines the
//! vocabulary.

pub mod assets;
pub mod lifecycle;
pub mod services;
pub mod storage;

pub use assets::{AssetSource, FsAssetSource, normalize_asset_path};
pub use lifecycle::{LifecycleEvent, SafeAreaInsets};
pub use services::{
    AdService, AudioFocus, BillingProductType, BillingService, EngineShim, GameServices,
    HapticKind, HapticService, MessageId, NoopPlatform, PlatformEvent, PlatformServices,
    SnapshotConflictPolicy, StorageService, UiCommand, UiDispatcher,
};
pub use storage::{
    StorageKeyError, StorageReply, StorageState, decode_reply, from_hex, to_hex, validate_key,
};
