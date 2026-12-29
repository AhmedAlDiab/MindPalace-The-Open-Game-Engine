use super::*;

#[test]
fn maps_interstitial_and_rewarded_requests() {
    assert_eq!(
        map_show_request(PortalAdKind::Interstitial, "level_end"),
        PortalAdAction::CommercialBreak {
            placement: "level_end".to_owned(),
        }
    );
    assert_eq!(
        map_show_request(PortalAdKind::Rewarded, "revive"),
        PortalAdAction::RewardedBreak {
            kind: PortalAdKind::Rewarded,
            placement: "revive".to_owned(),
        }
    );
    assert_eq!(
        map_load_request(PortalAdKind::RewardedInterstitial, "bonus"),
        PortalAdAction::Preload {
            kind: PortalAdKind::RewardedInterstitial,
            placement: "bonus".to_owned(),
        }
    );
}

#[test]
fn missing_portal_reply_fails_closed_as_valid_json() {
    let action = map_show_request(PortalAdKind::Rewarded, "extra_life");
    let reply = missing_portal_reply(&action);
    assert_eq!(reply.kind, PortalAdKind::Rewarded);
    assert_eq!(reply.event, "failed");
    assert_eq!(reply.placement, "extra_life");
    assert_eq!(reply.reason, "portal_unavailable");

    let parsed: serde_json::Value =
        serde_json::from_slice(&reply.to_json_bytes()).expect("valid json");
    assert_eq!(parsed["kind"], "rewarded");
    assert_eq!(parsed["event"], "failed");
    assert_eq!(parsed["placement"], "extra_life");
    assert_eq!(parsed["reason"], "portal_unavailable");
}

#[test]
fn lifecycle_transitions_deduplicate_start_and_stop() {
    let mut state = PortalLifecycleState::new();
    assert!(!state.is_gameplay_active());
    assert_eq!(state.on_pause(), None);
    assert_eq!(
        state.on_resume(),
        Some(PortalLifecycleAction::GameplayStart)
    );
    assert!(state.is_gameplay_active());
    assert_eq!(state.on_resume(), None);
    assert_eq!(state.on_pause(), Some(PortalLifecycleAction::GameplayStop));
    assert!(!state.is_gameplay_active());
    assert_eq!(state.on_pause(), None);
}

#[test]
fn unsupported_actions_preserve_placement_in_fallback_reply() {
    let banner = map_show_request(PortalAdKind::Banner, "bottom_bar");
    let reply = missing_portal_reply(&banner);
    assert_eq!(reply.kind, PortalAdKind::Banner);
    assert_eq!(reply.event, "failed");
    assert_eq!(reply.placement, "bottom_bar");
    assert_eq!(reply.reason, "portal_unsupported_ad_kind");

    let native = map_load_request(PortalAdKind::Native, "feed_card");
    let native_reply = missing_portal_reply(&native);
    assert_eq!(native_reply.kind, PortalAdKind::Native);
    assert_eq!(native_reply.event, "failed");
    assert_eq!(native_reply.placement, "feed_card");
    assert_eq!(native_reply.reason, "portal_unsupported_ad_kind");
}
