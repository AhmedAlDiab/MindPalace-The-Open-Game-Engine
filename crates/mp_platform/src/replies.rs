//! Typed decoders for JVM service reply payloads.
//!
//! Game code consumes `PlatformEvent` payloads through these enums instead
//! of parsing raw wire JSON by hand. Every decoder is total: malformed or
//! unknown payloads decode to the `Unknown`/error variants, never panic.

use serde::Deserialize;

// ---------------------------------------------------------------------------
// Ads (AD_EVENT)
// ---------------------------------------------------------------------------

/// Decoded interstitial/rewarded/init result from AdMob or LevelPlay.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum AdReply {
    Loaded {
        kind: String,
        placement: String,
    },
    LoadError {
        kind: String,
        placement: String,
        detail: String,
    },
    Shown {
        kind: String,
        placement: String,
    },
    Dismissed {
        kind: String,
        placement: String,
    },
    Rewarded {
        placement: String,
        reward_type: String,
        amount: i64,
    },
    ShowError {
        kind: String,
        placement: String,
        detail: String,
    },
    Initialized,
    InitError {
        detail: String,
    },
    #[default]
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
        "dismissed" => AdReply::Dismissed {
            kind: wire.kind,
            placement: wire.placement,
        },
        "rewarded" => {
            let (reward_type, amount) = parse_reward_detail(&wire.detail);
            AdReply::Rewarded {
                placement: wire.placement,
                reward_type,
                amount,
            }
        }
        "show_error" => AdReply::ShowError {
            kind: wire.kind,
            placement: wire.placement,
            detail: wire.detail,
        },
        "initialized" => AdReply::Initialized,
        "init_error" => AdReply::InitError {
            detail: wire.detail,
        },
        _ => AdReply::Unknown,
    }
}

/// LevelPlay rewards arrive as `"<name> x<amount>"`; AdMob as the item type.
fn parse_reward_detail(detail: &str) -> (String, i64) {
    if let Some((name, amount)) = detail.rsplit_once(" x") {
        if let Ok(amount) = amount.parse::<i64>() {
            return (name.to_owned(), amount);
        }
    }
    (detail.to_owned(), 0)
}

// ---------------------------------------------------------------------------
// Banners (BANNER_EVENT)
// ---------------------------------------------------------------------------

/// Banner lifecycle stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BannerEventKind {
    Loaded,
    LoadError,
    Shown,
    Hidden,
    Destroyed,
    Clicked,
    Opened,
    Closed,
    #[default]
    Unknown,
}

/// Decoded banner result. `height_px` is the rendered banner height in
/// physical pixels (0 on errors/hide/destroy) so games can clear bottom HUD.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BannerReply {
    pub event: BannerEventKind,
    pub placement: String,
    pub height_px: u32,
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
        "load_error" => BannerEventKind::LoadError,
        "shown" => BannerEventKind::Shown,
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
    Status {
        can_request_ads: bool,
        privacy_options_required: bool,
    },
    Error {
        message: String,
        code: i32,
    },
    #[default]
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
