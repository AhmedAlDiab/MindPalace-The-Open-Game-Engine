//! Web portal (`window.MPPortal`) ad and lifecycle bridge.
//!
//! The request-mapping, fallback-reply, and lifecycle-deduplication state
//! machine is portable (`std`-only) and tested natively without a browser
//! runtime. The `mp_runtime`/`mp_platform` adapters and JS interop helpers
//! compile only on `wasm32-unknown-unknown`.

/// Portal-level ad format classification independent of wasm-only crates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalAdKind {
    /// Interstitial / midgame break.
    Interstitial,
    /// Opt-in rewarded break.
    Rewarded,
    /// Rewarded interstitial break.
    RewardedInterstitial,
    /// Banner format (unsupported by `window.MPPortal`).
    Banner,
    /// Native format (unsupported by `window.MPPortal`).
    Native,
    /// App-open format (unsupported by `window.MPPortal`).
    AppOpen,
    /// Unknown or consent-only request.
    Unknown,
}

impl PortalAdKind {
    /// Canonical snake_case wire label matching `mp_platform::AdKind`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Banner => "banner",
            Self::Interstitial => "interstitial",
            Self::Rewarded => "rewarded",
            Self::AppOpen => "app_open",
            Self::RewardedInterstitial => "rewarded_interstitial",
            Self::Native => "native",
            Self::Unknown => "unknown",
        }
    }
}

/// Normalized portal operation derived from a runtime ad request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalAdAction {
    /// Invoke `window.MPPortal.commercialBreak()`.
    CommercialBreak {
        /// Logical placement name reported by the game.
        placement: String,
    },
    /// Invoke `window.MPPortal.rewardedBreak()`.
    RewardedBreak {
        /// Ad format (`Rewarded` or `RewardedInterstitial`).
        kind: PortalAdKind,
        /// Logical placement name reported by the game.
        placement: String,
    },
    /// Preload request handled immediately based on portal availability.
    Preload {
        /// Requested ad format.
        kind: PortalAdKind,
        /// Logical placement name reported by the game.
        placement: String,
    },
    /// Request has no `window.MPPortal` equivalent and fails closed.
    Unsupported {
        /// Requested ad format if known.
        kind: PortalAdKind,
        /// Logical placement name reported by the game, if any.
        placement: String,
        /// Human-readable reason for the failure reply.
        reason: &'static str,
    },
}

/// Terminal outcome of a portal ad break or fallback path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalAdOutcome {
    /// Interstitial / commercial break finished.
    CommercialCompleted {
        /// Logical placement name.
        placement: String,
    },
    /// Rewarded break completed and granted a reward.
    RewardedGranted {
        /// Ad format (`Rewarded` or `RewardedInterstitial`).
        kind: PortalAdKind,
        /// Logical placement name.
        placement: String,
    },
    /// Rewarded break ended without granting a reward.
    RewardedSkipped {
        /// Ad format (`Rewarded` or `RewardedInterstitial`).
        kind: PortalAdKind,
        /// Logical placement name.
        placement: String,
    },
    /// Portal preload completed immediately.
    Loaded {
        /// Requested ad format.
        kind: PortalAdKind,
        /// Logical placement name.
        placement: String,
    },
    /// `window.MPPortal` was absent or the request is unsupported.
    Unavailable {
        /// Ad format if known.
        kind: PortalAdKind,
        /// Logical placement name.
        placement: String,
        /// Machine-readable reason string.
        reason: &'static str,
    },
}

/// Portable wire reply matching `mp_platform::AdEventReply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalAdReply {
    /// Canonical `kind` label (`"interstitial"`, `"rewarded"`, etc.).
    pub kind: PortalAdKind,
    /// Canonical `event` label (`"loaded"`, `"closed"`, `"rewarded"`, `"failed"`).
    pub event: &'static str,
    /// Logical placement name.
    pub placement: String,
    /// Machine-readable failure reason (empty on success).
    pub reason: &'static str,
    /// Reward type string (empty unless `event == "rewarded"`).
    pub reward_type: &'static str,
    /// Reward amount (`1` on rewarded grant, `0` otherwise).
    pub amount: i64,
}

impl PortalAdReply {
    /// Serialize as compact UTF-8 JSON compatible with `mp_platform::decode_ad_event`.
    pub fn to_json_bytes(&self) -> Vec<u8> {
        serde_json::json!({
            "kind": self.kind.as_str(),
            "event": self.event,
            "placement": self.placement,
            "reason": self.reason,
            "reward_type": self.reward_type,
            "amount": self.amount,
        })
        .to_string()
        .into_bytes()
    }
}

/// Map a show request by format and placement to a [`PortalAdAction`].
pub fn map_show_request(kind: PortalAdKind, placement: impl Into<String>) -> PortalAdAction {
    match kind {
        PortalAdKind::Interstitial => PortalAdAction::CommercialBreak {
            placement: placement.into(),
        },
        PortalAdKind::Rewarded | PortalAdKind::RewardedInterstitial => {
            PortalAdAction::RewardedBreak {
                kind,
                placement: placement.into(),
            }
        }
        other => PortalAdAction::Unsupported {
            kind: other,
            placement: placement.into(),
            reason: "portal_unsupported_ad_kind",
        },
    }
}

/// Map a load request by format and placement to a [`PortalAdAction`].
pub fn map_load_request(kind: PortalAdKind, placement: impl Into<String>) -> PortalAdAction {
    match kind {
        PortalAdKind::Interstitial
        | PortalAdKind::Rewarded
        | PortalAdKind::RewardedInterstitial => PortalAdAction::Preload {
            kind,
            placement: placement.into(),
        },
        other => PortalAdAction::Unsupported {
            kind: other,
            placement: placement.into(),
            reason: "portal_unsupported_ad_kind",
        },
    }
}

/// Convert a [`PortalAdOutcome`] into a portable [`PortalAdReply`].
pub fn outcome_to_reply(outcome: PortalAdOutcome) -> PortalAdReply {
    match outcome {
        PortalAdOutcome::CommercialCompleted { placement } => PortalAdReply {
            kind: PortalAdKind::Interstitial,
            event: "closed",
            placement,
            reason: "",
            reward_type: "",
            amount: 0,
        },
        PortalAdOutcome::RewardedGranted { kind, placement } => PortalAdReply {
            kind,
            event: "rewarded",
            placement,
            reason: "",
            reward_type: "portal_reward",
            amount: 1,
        },
        PortalAdOutcome::RewardedSkipped { kind, placement } => PortalAdReply {
            kind,
            event: "closed",
            placement,
            reason: "",
            reward_type: "",
            amount: 0,
        },
        PortalAdOutcome::Loaded { kind, placement } => PortalAdReply {
            kind,
            event: "loaded",
            placement,
            reason: "",
            reward_type: "",
            amount: 0,
        },
        PortalAdOutcome::Unavailable {
            kind,
            placement,
            reason,
        } => PortalAdReply {
            kind,
            event: "failed",
            placement,
            reason,
            reward_type: "",
            amount: 0,
        },
    }
}

/// Return the fail-closed [`PortalAdReply`] when `window.MPPortal` is absent.
pub fn missing_portal_reply(action: &PortalAdAction) -> PortalAdReply {
    let (kind, placement, reason) = match action {
        PortalAdAction::CommercialBreak { placement } => (
            PortalAdKind::Interstitial,
            placement.as_str(),
            "portal_unavailable",
        ),
        PortalAdAction::RewardedBreak { kind, placement }
        | PortalAdAction::Preload { kind, placement } => {
            (*kind, placement.as_str(), "portal_unavailable")
        }
        PortalAdAction::Unsupported {
            kind,
            placement,
            reason,
        } => (*kind, placement.as_str(), *reason),
    };
    outcome_to_reply(PortalAdOutcome::Unavailable {
        kind,
        placement: placement.to_owned(),
        reason,
    })
}

#[path = "portal_lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{PortalLifecycleAction, PortalLifecycleState};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[path = "portal_bridge_js.rs"]
mod js;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) use js::{call_gameplay_start, dispatch_ad_request, sync_portal_visibility};

#[cfg(test)]
#[path = "portal_bridge_tests.rs"]
mod tests;
