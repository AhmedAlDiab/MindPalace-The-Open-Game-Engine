//! Opt-in zero-allocation mobile game helpers (0 KB when unused).
//!
//! Link this crate explicitly from a game crate when needed; core engine
//! crates and base examples never depend on `mp_mobile_kit`.
//!
//! Primary modules: [`ad_pacing`], [`draft_bag`], [`fsrs6`], [`ghost`], and [`tutorial`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod ad_pacing;
pub mod draft_bag;
pub mod flow;
pub mod fsrs6;
pub mod ghost;
pub mod ghost_codec;
pub mod haptic_ramp;
pub mod lifecycle;
pub mod tutorial;
pub mod undo;
pub mod virtual_joystick;

pub use ad_pacing::{AdPacingConfig, AdPacingDecision, AdPacingPolicy};
pub use draft_bag::DraftBag;
pub use flow::{AppFlow, FlowBackAction, FlowScreen, MAX_FLOW_DEPTH};
pub use fsrs6::{FSRS6_DEFAULT_WEIGHTS, Fsrs6, FsrsCard, FsrsOutcome, Rating};
pub use ghost::{GhostRecorder, MultiAgentTrail};
pub use ghost_codec::{
    GHOST_HEADER_BYTES, GHOST_MAGIC, GhostCodecError, GhostHeader, crc32_ieee, decode_ghost,
    encode_ghost_into,
};
pub use haptic_ramp::HapticRamp;
pub use lifecycle::{AutoResumeSlot, decode_versioned_or_migrate};
pub use tutorial::{TUTORIAL_SAVE_VERSION, TutorialSequencer, TutorialState, TutorialStep};
pub use undo::UndoStack;
pub use virtual_joystick::{ActionButtonCluster, ActionButtonZone, VirtualJoystick};

/// Prelude module.
pub mod prelude {
    pub use crate::ad_pacing::{AdPacingConfig, AdPacingDecision, AdPacingPolicy};
    pub use crate::draft_bag::DraftBag;
    pub use crate::flow::{AppFlow, FlowBackAction, FlowScreen, MAX_FLOW_DEPTH};
    pub use crate::fsrs6::{FSRS6_DEFAULT_WEIGHTS, Fsrs6, FsrsCard, FsrsOutcome, Rating};
    pub use crate::ghost::{GhostRecorder, MultiAgentTrail};
    pub use crate::ghost_codec::{
        GHOST_HEADER_BYTES, GHOST_MAGIC, GhostCodecError, GhostHeader, crc32_ieee, decode_ghost,
        encode_ghost_into,
    };
    pub use crate::haptic_ramp::HapticRamp;
    pub use crate::lifecycle::{AutoResumeSlot, decode_versioned_or_migrate};
    pub use crate::tutorial::{
        TUTORIAL_SAVE_VERSION, TutorialSequencer, TutorialState, TutorialStep,
    };
    pub use crate::undo::UndoStack;
    pub use crate::virtual_joystick::{ActionButtonCluster, ActionButtonZone, VirtualJoystick};
}
