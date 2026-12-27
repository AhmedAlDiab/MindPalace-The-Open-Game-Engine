//! Typed format and lifecycle decoding for both ad reply channels.
use serde::Deserialize;

/// All supported AdMob formats; unsupported provider formats fail explicitly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdKind {
    /// Banner variant.
    Banner,
    /// Interstitial variant.
    Interstitial,
    /// Rewarded variant.
    Rewarded,
    /// App open variant.
    AppOpen,
    /// Rewarded interstitial variant.
    RewardedInterstitial,
    /// Native variant.
    Native,
    #[default]
    #[serde(other)]
    /// Unknown variant.
    Unknown,
}

impl AdKind {
    /// Number of supported formats plus the `Unknown` bucket.
    pub const COUNT: usize = 7;

    /// Index.
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
/// Ad event kind enumeration.
pub enum AdEventKind {
    /// Loaded variant.
    Loaded,
    /// Shown variant.
    Shown,
    #[serde(alias = "dismissed")]
    /// Closed variant.
    Closed,
    /// Rewarded variant.
    Rewarded,
    /// Hidden variant.
    Hidden,
    /// Destroyed variant.
    Destroyed,
    /// Clicked variant.
    Clicked,
    /// Impression variant.
    Impression,
    #[serde(alias = "load_error", alias = "show_error", alias = "init_error")]
    /// Failed variant.
    Failed,
    /// Initialized variant.
    Initialized,
    #[default]
    #[serde(other)]
    /// Unknown variant.
    Unknown,
}

/// Unified reply. Reward callbacks retain their format, including rewarded interstitials.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AdEventReply {
    /// Kind.
    pub kind: AdKind,
    /// Event.
    pub event: AdEventKind,
    /// Placement.
    pub placement: String,
    /// Reason.
    pub reason: String,
    /// Detail.
    pub detail: String,
    /// Reward type.
    pub reward_type: String,
    /// Amount.
    pub amount: i64,
    /// Height in pixels.
    pub height_px: u32,
}

/// Decode either `PlatformEvent::AdEvent` or `BannerEvent`; other events return `None`.
pub fn decode_ad_event(event: &crate::PlatformEvent) -> Option<AdEventReply> {
    let (payload, banner) = match event {
        crate::PlatformEvent::AdEvent(payload) => (payload, false),
        crate::PlatformEvent::BannerEvent(payload) => (payload, true),
        _ => return None,
    };
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Wire {
        #[serde(flatten)]
        reply: AdEventReply,
        status: AdEventKind,
    }
    let wire = serde_json::from_slice::<Wire>(payload).unwrap_or_default();
    let mut reply = wire.reply;
    reply.amount = crate::replies::reward_amount(reply.amount);
    if reply.event == AdEventKind::Unknown {
        reply.event = wire.status;
    }
    if banner {
        reply.kind = AdKind::Banner;
    }
    Some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_formats_and_lifecycle_channels_decode() {
        for (name, kind) in [
            ("banner", AdKind::Banner),
            ("interstitial", AdKind::Interstitial),
            ("rewarded", AdKind::Rewarded),
            ("app_open", AdKind::AppOpen),
            ("rewarded_interstitial", AdKind::RewardedInterstitial),
            ("native", AdKind::Native),
        ] {
            for (name_event, stage) in [
                ("loaded", AdEventKind::Loaded),
                ("shown", AdEventKind::Shown),
                ("closed", AdEventKind::Closed),
                ("dismissed", AdEventKind::Closed),
                ("hidden", AdEventKind::Hidden),
                ("clicked", AdEventKind::Clicked),
                ("failed", AdEventKind::Failed),
                ("load_error", AdEventKind::Failed),
                ("show_error", AdEventKind::Failed),
                ("init_error", AdEventKind::Failed),
            ] {
                let bytes =
                    format!(r#"{{"kind":"{name}","event":"{name_event}","placement":"unit"}}"#)
                        .into_bytes();
                let event = if kind == AdKind::Banner {
                    crate::PlatformEvent::BannerEvent(bytes)
                } else {
                    crate::PlatformEvent::AdEvent(bytes)
                };
                let reply = decode_ad_event(&event).unwrap();
                assert_eq!((reply.kind, reply.event), (kind, stage));
            }
        }
        let reply = decode_ad_event(&crate::PlatformEvent::AdEvent(br#"{"kind":"rewarded_interstitial","event":"rewarded","amount":5,"reward_type":"coins"}"#.to_vec())).unwrap();
        assert_eq!(
            (reply.kind, reply.event, reply.amount),
            (AdKind::RewardedInterstitial, AdEventKind::Rewarded, 5)
        );
        let reply = decode_ad_event(&crate::PlatformEvent::AdEvent(
            br#"{"kind":"native","status":"failed","reason":"unsupported_format"}"#.to_vec(),
        ))
        .unwrap();
        assert_eq!(reply.event, AdEventKind::Failed);
        assert_eq!(reply.reason, "unsupported_format");
        let reply = decode_ad_event(&crate::PlatformEvent::AdEvent(
            br#"{"kind":"native","event":"failed","status":"failed","reason":"not_ready"}"#
                .to_vec(),
        ))
        .unwrap();
        assert_eq!(
            (reply.kind, reply.event),
            (AdKind::Native, AdEventKind::Failed)
        );
        assert_eq!(
            decode_ad_event(&crate::PlatformEvent::AdEvent(b"bad".to_vec())).unwrap(),
            AdEventReply::default()
        );
        assert!(decode_ad_event(&crate::PlatformEvent::BackPress).is_none());
    }

    #[test]
    fn failure_stage_aliases_keep_reason_and_detail() {
        for stage in ["load_error", "show_error", "init_error"] {
            let event = crate::PlatformEvent::AdEvent(
                format!(
                    r#"{{"kind":"interstitial","event":"{stage}","reason":"sdk","detail":"sdk"}}"#
                )
                .into_bytes(),
            );
            let reply = decode_ad_event(&event).unwrap();
            assert_eq!(reply.event, AdEventKind::Failed);
            assert_eq!(reply.reason, "sdk");
            assert_eq!(reply.detail, "sdk");
        }
    }
}
