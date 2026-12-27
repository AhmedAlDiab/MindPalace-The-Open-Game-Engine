//! Tests for `ad_pacing`, kept separate to keep `ad_pacing.rs` under 300 lines.

use super::*;

fn reply(kind: AdKind, event: AdEventKind) -> AdEventReply {
    AdEventReply {
        kind,
        event,
        ..AdEventReply::default()
    }
}

#[test]
fn interstitial_cadence_and_rewarded_cooldown() {
    let mut p = AdPacingPolicy::new(AdPacingConfig::default());
    p.record_round_end();
    p.record_round_end();
    assert!(!p.can_show_interstitial());
    p.record_round_end();
    assert!(p.can_show_interstitial());
    p.on_ad_event(&reply(AdKind::Rewarded, AdEventKind::Rewarded));
    assert!(!p.can_show_interstitial());
    p.tick(44.0);
    assert!(!p.can_show_interstitial());
    p.tick(2.0);
    assert!(p.can_show_interstitial());
}

#[test]
fn banner_delay_tutorial_deferral_backoff_stale_and_unknown() {
    let mut p = AdPacingPolicy::new(AdPacingConfig::default());
    p.set_tutorial_active(true);
    p.tick(70.0);
    assert!(!p.should_request_banner());
    p.set_tutorial_active(false);
    assert!(p.should_request_banner());
    p.on_ad_event(&reply(AdKind::Banner, AdEventKind::Failed));
    assert!(!p.should_request_banner());
    p.tick(4.0);
    assert!(p.should_request_banner());
    p.banner_requested = true;
    let d = p.tick(21.0);
    assert!(d.release_stale_banner);
    p.on_ad_event(&reply(AdKind::Banner, AdEventKind::Unknown));
    assert_eq!(p.unknown_event_count(), 1);
}

#[test]
fn non_finite_config_and_extreme_dt_never_deadlock_or_poison() {
    let poisoned = AdPacingConfig {
        interstitial_cadence: 0,
        post_rewarded_cooldown_secs: f32::INFINITY,
        banner_delay_secs: f32::NAN,
        defer_banner_during_tutorial: false,
        retry_base_secs: f32::INFINITY,
        retry_max_secs: f32::NAN,
        banner_reservation_timeout_secs: f32::NEG_INFINITY,
    };
    let clean = poisoned.sanitized();
    assert_eq!(clean.interstitial_cadence, 1);
    assert!(clean.post_rewarded_cooldown_secs.is_finite());
    assert!(clean.banner_delay_secs.is_finite());
    assert!(clean.retry_base_secs.is_finite());
    assert!(clean.retry_max_secs >= clean.retry_base_secs);
    assert!(clean.banner_reservation_timeout_secs.is_finite());

    let mut p = AdPacingPolicy::new(poisoned);
    p.record_round_end();
    p.on_ad_event(&reply(AdKind::Rewarded, AdEventKind::Rewarded));
    p.on_ad_event(&reply(AdKind::Interstitial, AdEventKind::Failed));
    assert!(!p.can_show_interstitial());
    p.tick(1000.0);
    assert!(p.can_show_interstitial());
    assert!(p.should_request_banner());

    // Repeated f32::MAX ticks must saturate instead of overflowing to +Inf.
    p.banner_requested = true;
    let first = p.tick(f32::MAX);
    assert!(first.release_stale_banner);
    assert!(p.session_secs.is_finite());
    assert!(p.banner_pending_secs.is_finite());
    p.banner_requested = true;
    let second = p.tick(f32::MAX);
    assert!(second.release_stale_banner);
    assert!(p.session_secs.is_finite());
    assert!(p.banner_pending_secs.is_finite());

    // Retry backoff exponentiation stays finite even at f32::MAX base.
    let mut huge = AdPacingPolicy::new(AdPacingConfig {
        retry_base_secs: f32::MAX,
        retry_max_secs: f32::MAX,
        ..AdPacingConfig::default()
    });
    for _ in 0..10 {
        huge.on_ad_event(&reply(AdKind::Banner, AdEventKind::Failed));
    }
    assert!(huge.retry_remaining[AdKind::Banner.index()].is_finite());
}
