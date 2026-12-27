//! Typed decoders for JVM service reply payloads.
//!
//! Game code consumes `PlatformEvent` payloads through these enums instead
//! of parsing raw wire JSON by hand. Every decoder is total: malformed or
//! unknown payloads decode to the `Unknown`/error variants, never panic.

use serde::Deserialize;

// ---------------------------------------------------------------------------
// Ads (AD_EVENT)
// ---------------------------------------------------------------------------

/// Decoded ad/init result. Use `decode_ad_event` to retain typed reward formats.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum AdReply {
    /// Loaded variant.
    Loaded {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
    },
    /// Load error variant.
    LoadError {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
        /// Detail.
        detail: String,
    },
    /// Shown variant.
    Shown {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
    },
    /// Dismissed variant.
    Dismissed {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
    },
    /// Rewarded variant.
    Rewarded {
        /// Placement.
        placement: String,
        /// Reward type.
        reward_type: String,
        /// Amount.
        amount: i64,
    },
    /// Show error variant.
    ShowError {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
        /// Detail.
        detail: String,
    },
    /// Failed variant.
    Failed {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
        /// Reason.
        reason: String,
    },
    /// Hidden variant.
    Hidden {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
    },
    /// Clicked variant.
    Clicked {
        /// Kind.
        kind: String,
        /// Placement.
        placement: String,
    },
    /// Initialized variant.
    Initialized,
    /// Init error variant.
    InitError {
        /// Detail.
        detail: String,
    },
    #[default]
    /// Unknown variant.
    Unknown,
}

#[derive(Deserialize, Default)]
struct AdWire {
    #[serde(default)]
    event: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    placement: String,
    #[serde(default)]
    detail: String,
    /// Explicit reward fields emitted by both adapters since M8.6. Older
    /// payloads carry only `detail`, which stays supported below.
    #[serde(default)]
    reward_type: String,
    #[serde(default)]
    amount: Option<i64>,
    #[serde(default)]
    reason: String,
}

/// Decode an `AD_EVENT` payload:
/// `{"event":"loaded","kind":"interstitial","placement":"<id>"}` etc.
pub fn decode_ad_reply(payload: &[u8]) -> AdReply {
    let Ok(wire) = serde_json::from_slice::<AdWire>(payload) else {
        return AdReply::Unknown;
    };
    match wire.event.as_str() {
        "loaded" => AdReply::Loaded {
            kind: wire.kind,
            placement: wire.placement,
        },
        "load_error" => AdReply::LoadError {
            kind: wire.kind,
            placement: wire.placement,
            detail: wire.detail,
        },
        "shown" => AdReply::Shown {
            kind: wire.kind,
            placement: wire.placement,
        },
        "dismissed" | "closed" => AdReply::Dismissed {
            kind: wire.kind,
            placement: wire.placement,
        },
        "rewarded" => {
            // Prefer the explicit `reward_type`/`amount` fields; fall back to
            // the legacy `"<name> x<amount>"` / bare-type `detail` strings.
            let (reward_type, amount) = if !wire.reward_type.is_empty() || wire.amount.is_some() {
                (wire.reward_type, wire.amount.unwrap_or(0))
            } else {
                parse_reward_detail(&wire.detail)
            };
            AdReply::Rewarded {
                placement: wire.placement,
                reward_type,
                amount: reward_amount(amount),
            }
        }
        "show_error" => AdReply::ShowError {
            kind: wire.kind,
            placement: wire.placement,
            detail: wire.detail,
        },
        "initialized" => AdReply::Initialized,
        "failed" => AdReply::Failed {
            kind: wire.kind,
            placement: wire.placement,
            reason: wire.reason,
        },
        "hidden" => AdReply::Hidden {
            kind: wire.kind,
            placement: wire.placement,
        },
        "clicked" => AdReply::Clicked {
            kind: wire.kind,
            placement: wire.placement,
        },
        "init_error" => AdReply::InitError {
            detail: wire.detail,
        },
        _ => AdReply::Unknown,
    }
}

/// LevelPlay rewards arrive as `"<name> x<amount>"`; AdMob as the item type.
fn parse_reward_detail(detail: &str) -> (String, i64) {
    if let Some((name, amount)) = detail.rsplit_once(" x")
        && let Ok(amount) = amount.parse::<i64>()
    {
        return (name.to_owned(), amount);
    }
    (detail.to_owned(), 0)
}

// ---------------------------------------------------------------------------
// Banners (BANNER_EVENT)
// ---------------------------------------------------------------------------

/// Banner lifecycle stage. `ShowError` is distinct from `LoadError`: the ad
/// loaded but the SDK refused to display it. `Opened`/`Closed` remain for
/// payloads recorded before M8.6; current adapters emit only the unified set
/// (`loaded`, `load_error`, `shown`, `show_error`, `hidden`, `destroyed`,
/// `clicked`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BannerEventKind {
    /// Loaded variant.
    Loaded,
    /// Load error variant.
    LoadError,
    /// Shown variant.
    Shown,
    /// Show error variant.
    ShowError,
    /// Hidden variant.
    Hidden,
    /// Destroyed variant.
    Destroyed,
    /// Clicked variant.
    Clicked,
    /// Opened variant.
    Opened,
    /// Closed variant.
    Closed,
    #[default]
    /// Unknown variant.
    Unknown,
}

/// Decoded banner result. `height_px` is total bottom container occupancy in
/// physical pixels, including the navigation inset (0 while hidden or on error).
/// Hosts merge it with the system bottom inset using `max`, never addition.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BannerReply {
    /// Event.
    pub event: BannerEventKind,
    /// Placement.
    pub placement: String,
    /// Height in pixels.
    pub height_px: u32,
    /// Detail.
    pub detail: Option<String>,
}

#[derive(Deserialize, Default)]
struct BannerWire {
    #[serde(default)]
    event: String,
    #[serde(default)]
    placement: String,
    #[serde(default)]
    height_px: u32,
    #[serde(default)]
    detail: Option<String>,
}

/// Decode a `BANNER_EVENT` payload.
pub fn decode_banner_reply(payload: &[u8]) -> BannerReply {
    let Ok(wire) = serde_json::from_slice::<BannerWire>(payload) else {
        return BannerReply::default();
    };
    let event = match wire.event.as_str() {
        "loaded" => BannerEventKind::Loaded,
        "load_error" | "failed" => BannerEventKind::LoadError,
        "shown" => BannerEventKind::Shown,
        "show_error" => BannerEventKind::ShowError,
        "hidden" => BannerEventKind::Hidden,
        "destroyed" => BannerEventKind::Destroyed,
        "clicked" => BannerEventKind::Clicked,
        "opened" => BannerEventKind::Opened,
        "closed" => BannerEventKind::Closed,
        _ => BannerEventKind::Unknown,
    };
    BannerReply {
        event,
        placement: wire.placement,
        height_px: wire.height_px,
        detail: wire.detail,
    }
}

// ---------------------------------------------------------------------------
// UMP consent (CONSENT_EVENT)
// ---------------------------------------------------------------------------

/// Decoded UMP consent result.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ConsentReply {
    /// Status variant.
    Status {
        /// Whether can request ads is enabled.
        can_request_ads: bool,
        /// Whether privacy options required is enabled.
        privacy_options_required: bool,
    },
    /// Error variant.
    Error {
        /// Message.
        message: String,
        /// Code.
        code: i32,
    },
    #[default]
    /// Unknown variant.
    Unknown,
}

#[derive(Deserialize, Default)]
struct ConsentWire {
    #[serde(default, rename = "canRequestAds")]
    can_request_ads: Option<bool>,
    #[serde(default, rename = "privacyOptionsRequired")]
    privacy_options_required: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<i32>,
}

/// Decode a `CONSENT_EVENT` payload.
pub fn decode_consent_reply(payload: &[u8]) -> ConsentReply {
    let Ok(wire) = serde_json::from_slice::<ConsentWire>(payload) else {
        return ConsentReply::Unknown;
    };
    if let Some(message) = wire.error {
        return ConsentReply::Error {
            message,
            code: wire.code.unwrap_or(0),
        };
    }
    match (wire.can_request_ads, wire.privacy_options_required) {
        (Some(can_request_ads), Some(privacy_options_required)) => ConsentReply::Status {
            can_request_ads,
            privacy_options_required,
        },
        _ => ConsentReply::Unknown,
    }
}

#[cfg(test)]
#[path = "replies_tests.rs"]
mod tests;

pub(crate) fn reward_amount(value: i64) -> i64 {
    if value < 0 {
        log::warn!("negative ad reward {value} clamped to zero");
        0
    } else {
        value
    }
}
#[test]
fn negative_reward_amount_clamps_to_zero() {
    for payload in [
        br#"{"event":"rewarded","amount":-5}"#.as_slice(),
        br#"{"event":"rewarded","detail":"coins x-2"}"#,
    ] {
        assert!(matches!(
            decode_ad_reply(payload),
            AdReply::Rewarded { amount: 0, .. }
        ));
        assert_eq!(
            crate::ads::decode_ad_event(&crate::PlatformEvent::AdEvent(payload.to_vec()))
                .unwrap()
                .amount,
            0
        );
    }
}
