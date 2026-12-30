use super::*;
use mp_platform::{AdEventKind, AdKind, AdService, ConsentReply, PlatformEvent, SafeAreaInsets};
use mp_runtime::AdRequest;
use std::sync::Mutex;

#[derive(Default)]
struct Ads(Mutex<Vec<(String, [i32; 4], bool)>>);
impl AdService for Ads {
    fn load_interstitial(&self, _: &str) {}
    fn show_interstitial(&self, _: &str) {}
    fn load_rewarded(&self, _: &str) {}
    fn show_rewarded(&self, _: &str) {}
    fn load_app_open(&self, _: &str) {}
    fn show_app_open(&self, _: &str) {}
    fn load_rewarded_interstitial(&self, _: &str) {}
    fn show_rewarded_interstitial(&self, _: &str) {}
    fn load_native(&self, _: &str) {}
    fn show_native(&self, placement: &str, rect: [i32; 4], dark: bool) {
        self.0.lock().unwrap().push((placement.into(), rect, dark));
    }
    fn hide_native(&self) {}
}
fn app() -> GameApp {
    GameApp::from_scene(crate::fallback_scene(), 42).unwrap()
}

#[test]
fn host_dispatch_converts_native_and_preserves_physical_rectangles() {
    let mut app = app();
    let mut insets = crate::insets::HostInsets::default();
    insets.set_surface(Some((1080, 2400)));
    insets.set_surface(None);
    app.set_surface_size(insets.surface_size());
    let canvas = app.canvas_size();
    let rect = [10., 20., 100., 50.];
    let expected =
        crate::canvas_rect_to_physical(rect, [1080, 2400], [canvas.0 as f32, canvas.1 as f32]);
    app.request_ad(AdRequest::ShowNative {
        placement: "canvas".into(),
        canvas_rect: rect,
        dark: true,
    });
    app.request_ad(AdRequest::ShowNativePhysical {
        placement: "physical".into(),
        rect_px: [1, 2, 3, 4],
        dark: false,
    });
    let ads = Ads::default();
    drain_ads(&mut app, Some(&ads));
    assert_eq!(
        *ads.0.lock().unwrap(),
        vec![
            ("canvas".into(), expected, true),
            ("physical".into(), [1, 2, 3, 4], false)
        ]
    );
    assert_eq!(app.surface_size(), Some([1080, 2400]));
    assert_eq!(app.drain_ad_requests().count(), 0);
}

#[test]
fn unknown_surface_is_safe_and_disabled_provider_drains() {
    let mut app = app();
    let ads = Ads::default();
    app.request_ad(AdRequest::ShowNative {
        placement: "early".into(),
        canvas_rect: [0., 0., 10., 10.],
        dark: false,
    });
    drain_ads(&mut app, Some(&ads));
    assert_eq!(ads.0.lock().unwrap()[0].1, [0; 4]);
    app.request_ad(AdRequest::HideNative);
    drain_ads(&mut app, None);
    assert_eq!(app.drain_ad_requests().count(), 0);
}

#[test]
fn banner_delivery_has_one_inset_owner_and_consent_is_forwarded() {
    let mut app = app();
    let mut insets = crate::insets::HostInsets::default();
    let canvas = app.canvas_size();
    insets.set_surface(Some((canvas.0 * 3, canvas.1 * 3)));
    insets.set_safe_area(SafeAreaInsets::new(0, 0, 0, 48));
    let payload = br#"{"event":"shown","placement":"banner","height_px":198}"#.to_vec();
    insets.apply_banner(&mp_platform::decode_banner_reply(&payload));
    app.set_safe_area(
        insets.canvas_area_for(mp_runtime::viewport::ViewportMode::Letterbox, canvas),
    );
    for _ in 0..2 {
        deliver_ad_event(&mut app, &PlatformEvent::BannerEvent(payload.clone()));
    }
    assert_eq!(app.safe_area().bottom, 66);
    assert_eq!(app.ad_state(AdKind::Banner), mp_runtime::AdState::Shown);
    assert_eq!(app.take_ad_event().unwrap().event, AdEventKind::Shown);
    deliver_ad_event(
        &mut app,
        &PlatformEvent::ConsentEvent(
            br#"{"canRequestAds":true,"privacyOptionsRequired":false}"#.to_vec(),
        ),
    );
    assert_eq!(
        app.take_consent_event(),
        Some(ConsentReply::Status {
            can_request_ads: true,
            privacy_options_required: false
        })
    );
}

#[test]
fn billing_and_games_events_route_to_runtime_queues() {
    let mut app = app();
    deliver_service_event(
        &mut app,
        &PlatformEvent::PurchaseResult(
            br#"{"event":"billing_setup","responseCode":0,"detail":"ok"}"#.to_vec(),
        ),
    );
    let reply = app.take_billing_reply().expect("billing reply");
    assert!(reply.is_ok());

    deliver_service_event(
        &mut app,
        &PlatformEvent::AuthResult(br#"{"signedIn":false,"error":"canceled"}"#.to_vec()),
    );
    assert_eq!(
        app.take_auth_reply(),
        Some(mp_platform::AuthReply::SignedOut {
            error: Some("canceled".into())
        })
    );

    deliver_service_event(
        &mut app,
        &PlatformEvent::OpResult(
            br#"{"op":"snapshot_read","name":"save1","ok":true,"hex":"deadbeef"}"#.to_vec(),
        ),
    );
    let op = app.take_gpgs_op_reply().expect("op reply");
    assert!(op.ok);
    assert_eq!(op.data, Some(vec![0xde, 0xad, 0xbe, 0xef]));

    deliver_service_event(
        &mut app,
        &PlatformEvent::ClipboardResult(br#"{"ok":true,"text":"copied"}"#.to_vec()),
    );
    let clip = app.clipboard_replies().next().expect("clipboard reply");
    assert!(clip.ok);
    assert_eq!(clip.text.as_deref(), Some("copied"));

    deliver_service_event(
        &mut app,
        &PlatformEvent::ImeEvent(br#"{"kind":"submit","text":"Player1"}"#.to_vec()),
    );
    let ime = app.ime_events().next().expect("ime event");
    assert_eq!(ime.kind, mp_runtime::host_requests::ImeEventKind::Submit);
    assert_eq!(ime.text, "Player1");
}

#[test]
fn strip_launch_probe_key_removes_only_probe_entry() {
    let reply = mp_platform::StorageReply::Keys(vec![
        "save_1".to_owned(),
        LAUNCH_PROBE_KEY.to_owned(),
        "prefs".to_owned(),
    ]);
    assert_eq!(
        strip_launch_probe_key(reply),
        mp_platform::StorageReply::Keys(vec!["save_1".to_owned(), "prefs".to_owned()])
    );
}

#[test]
fn format_swap_error_check_propagates_rebuild_and_restore_errors() {
    let err = format_swap_error_check(Err("target fail"), || Ok(vec![1]), || Ok(()));
    assert!(err.unwrap_err().contains("target fail"));

    let err = format_swap_error_check(Ok::<(), &str>(()), || Ok(vec![1]), || Err("restore fail"));
    assert!(err.unwrap_err().contains("restore fail"));

    assert_eq!(
        format_swap_error_check(Ok::<(), &str>(()), || Ok(vec![4, 2]), || Ok(())),
        Ok(vec![4, 2])
    );
}
