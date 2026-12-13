use mp_runtime::prelude::*;

fn app() -> GameApp {
    GameApp::from_scene(
        serde_json::from_str(
            r#"{"version":1,"name":"ads","canvas":{"width":360,"height":640},"root_entities":[]}"#,
        )
        .unwrap(),
        42,
    )
    .unwrap()
}
fn event(stage: AdEventKind, number: i64) -> AdEventReply {
    AdEventReply {
        kind: AdKind::Rewarded,
        event: stage,
        amount: number,
        ..Default::default()
    }
}

#[test]
fn requests_are_bounded_and_fifo() {
    let mut app = app();
    for i in 0..16 {
        assert!(app.request_ad(AdRequest::Load {
            kind: AdKind::Banner,
            placement: i.to_string()
        }));
    }
    assert!(!app.request_ad(AdRequest::HideBanner));
    let requests: Vec<_> = app.drain_ad_requests().collect();
    assert_eq!(requests.len(), 16);
    for (i, request) in requests.into_iter().enumerate() {
        assert_eq!(
            request,
            AdRequest::Load {
                kind: AdKind::Banner,
                placement: i.to_string()
            }
        );
    }
    assert!(app.request_ad(AdRequest::DestroyBanner));
    assert_eq!(
        app.drain_ad_requests().next(),
        Some(AdRequest::DestroyBanner)
    );
}

#[test]
fn overflow_evicts_oldest_observations_and_retains_terminal_fifo() {
    let mut app = app();
    for i in 0..64 {
        app.push_ad_event(event(
            if i % 2 == 0 {
                AdEventKind::Clicked
            } else {
                AdEventKind::Loaded
            },
            i,
        ));
    }
    for (i, stage) in [
        AdEventKind::Closed,
        AdEventKind::Rewarded,
        AdEventKind::Failed,
        AdEventKind::Hidden,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(app.push_ad_event(event(stage, 64 + i as i64)));
    }
    let mut numbers = Vec::new();
    while let Some(event) = app.take_ad_event() {
        numbers.push(event.amount);
    }
    let expected: Vec<_> = (0..68).filter(|i| ![0, 2, 4, 6].contains(i)).collect();
    assert_eq!(numbers, expected);
    assert_eq!(app.dropped_ad_events(), 4);
    // Force physical ring wrap, then exercise non-head eviction again.
    for i in 0..64 {
        app.push_ad_event(event(AdEventKind::Shown, i));
    }
    assert!(app.push_ad_event(event(AdEventKind::Rewarded, 99)));
    assert_eq!(app.take_ad_event().unwrap().amount, 1);
}

#[test]
fn all_terminal_overflow_is_visible_and_never_evicted_for_observations() {
    let mut app = app();
    for i in 0..64 {
        app.push_ad_event(event(AdEventKind::Closed, i));
    }
    assert!(!app.push_ad_event(event(AdEventKind::Impression, 64)));
    assert!(!app.push_ad_event(event(AdEventKind::Rewarded, 65)));
    assert_eq!(app.dropped_ad_events(), 2);
    assert_eq!(app.take_ad_event().unwrap().amount, 1);
    for _ in 0..62 {
        app.take_ad_event();
    }
    assert_eq!(app.take_ad_event().unwrap().event, AdEventKind::Rewarded);
}

#[test]
fn snapshots_do_not_consume_and_resume_is_latched() {
    let mut app = app();
    assert_eq!(app.ad_state(AdKind::Rewarded), AdState::Idle);
    app.push_ad_event(event(AdEventKind::Loaded, 1));
    app.push_ad_event(event(AdEventKind::Shown, 2));
    assert_eq!(app.ad_state(AdKind::Rewarded), AdState::Shown);
    assert_eq!(app.ad_state(AdKind::Rewarded), AdState::Shown);
    assert_eq!(app.take_ad_event().unwrap().amount, 1);
    assert_eq!(app.take_ad_event().unwrap().amount, 2);
    let first = ConsentReply::Status {
        can_request_ads: false,
        privacy_options_required: true,
    };
    let last = ConsentReply::Status {
        can_request_ads: true,
        privacy_options_required: false,
    };
    app.push_consent_event(first.clone());
    app.push_consent_event(last.clone());
    assert_eq!(app.consent_state(), Some(&last));
    assert_eq!(app.take_consent_event(), Some(first));
    assert_eq!(app.take_consent_event(), Some(last.clone()));
    assert_eq!(app.consent_state(), Some(&last));
    assert_eq!(app.take_consent_event(), None);
    assert!(!app.take_host_resumed());
    app.push_host_resumed();
    app.push_host_resumed();
    assert!(app.take_host_resumed());
    assert!(!app.take_host_resumed());
    assert_eq!(app.surface_size(), None);
    app.set_surface_size(Some([1080, 1920]));
    for gap in [None, Some([0, 1920]), Some([1080, 0])] {
        app.set_surface_size(gap);
        assert_eq!(app.surface_size(), Some([1080, 1920]));
    }
}

#[test]
fn consent_queue_preserves_fifo_across_wraparound() {
    let mut a = app();
    for _ in 0..10 {
        let r = |i| ConsentReply::Status {
            can_request_ads: i == 0,
            privacy_options_required: i == 2,
        };
        for i in 0..3 {
            a.push_consent_event(r(i));
        }
        for i in 0..3 {
            assert_eq!(a.take_consent_event(), Some(r(i)));
        }
    }
}
