//! Single-import prelude for game code.
//!
//! `use mp_runtime::prelude::*;` brings every type a typical MindPalace game
//! touches — core math, ECS, runtime, UI, audio, storage and platform — into
//! scope in one line, so agent-written games never need to know which crate a
//! type lives in. Grows staged per milestone; only items that already exist
//! are re-exported.

pub use mp_audio::{AudioBus, AudioHandle, ClipBank, ClipId};
pub use mp_core::{Aabb2d, Circle2d, Color, DeterministicRng, Easing, StableId, Vec2};
pub use mp_ecs::MpWorld;
pub use mp_platform::replies::{
    AdReply, BannerEventKind, BannerReply, ConsentReply, decode_ad_reply, decode_banner_reply,
    decode_consent_reply,
};
pub use mp_platform::replies_billing::{
    AuthReply, BillingReply, GpgsOpReply, ProductInfo, PurchaseInfo, PurchaseState,
    decode_auth_reply, decode_billing_reply, decode_gpgs_op_reply,
};
pub use mp_platform::storage::{StorageError, SyncStorage};
pub use mp_platform::{HapticKind, HapticPrimitive, PlatformEvent, SafeAreaInsets, UiCommand};

pub use crate::flipbook::FlipbookPool;
pub use crate::particles::{EmitterSpec, ParticlePool};
pub use crate::storage::{SaveError, VersionedSave};
pub use crate::transition::{SceneTransition, TransitionKind};
pub use crate::tween::{TweenPool, TweenProperty};
pub use crate::ui::{
    ModalStack, Spotlight, ToastQueue, UiTheme, UiTree, WidgetEvent, WidgetEventSink, ui_tree_for,
};
pub use crate::{FixedStage, GameApp, GamePlugin, TouchEvent, TouchPhase};

// `Arc` is part of the copy-paste `GamePlugin::audio_bank` signature, so the
// prelude re-exports it: the skill pack's snippet must compile with one import.
pub use std::sync::Arc;
