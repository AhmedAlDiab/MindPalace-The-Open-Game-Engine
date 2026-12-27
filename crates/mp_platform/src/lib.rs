//! Platform-agnostic lifecycle and service seams.
//!
//! The renderer deliberately knows nothing about Android. This crate is the
//! single place where "the surface was destroyed" or "the process was paused"
//! is expressed, so the renderer and the game loop can be driven identically
//! on a desktop preview and on a `GameActivity`.
//!
//! The Android adapter lives in `mp_android`; this crate only defines the
//! vocabulary.
//!
//! Primary types: [`PlatformEvent`], [`SafeAreaInsets`], [`AssetSource`],
//! [`FsAssetSource`], [`StorageService`], and [`MessageId`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod ads;
pub mod assets;
pub mod lifecycle;
pub mod replies;
pub mod replies_billing;
pub mod services;
pub mod storage;

pub use ads::{AdEventKind, AdEventReply, AdKind, decode_ad_event};
pub use assets::{AssetSource, FsAssetSource, normalize_asset_path};
pub use lifecycle::{LifecycleEvent, SafeAreaInsets};
pub use replies::{
    AdReply, BannerEventKind, BannerReply, ConsentReply, decode_ad_reply, decode_banner_reply,
    decode_consent_reply,
};
pub use replies_billing::{
    AuthReply, BillingReply, GpgsOpReply, ProductInfo, PurchaseInfo, PurchaseSource, PurchaseState,
    decode_auth_reply, decode_billing_reply, decode_billing_reply_with_source,
    decode_gpgs_op_reply,
};
pub use services::{
    AdService, AudioFocus, BillingProductType, BillingService, EngineShim, GameServices,
    HapticKind, HapticPrimitive, HapticService, MessageId, NoopPlatform, PlatformEvent,
    PlatformServices, SnapshotConflictPolicy, StorageService, UiCommand, UiDispatcher,
};
pub use storage::{
    StorageKeyError, StorageReply, StorageState, decode_reply, from_hex, to_hex, validate_key,
};
