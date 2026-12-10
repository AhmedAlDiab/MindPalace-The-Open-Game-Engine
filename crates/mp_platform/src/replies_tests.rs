use super::*;

#[test]
fn ad_replies_decode_adapter_shapes() {
    assert_eq!(
        decode_ad_reply(br#"{"event":"loaded","kind":"interstitial","placement":"home"}"#),
        AdReply::Loaded {
            kind: "interstitial".into(),
            placement: "home".into()
        }
    );
    assert_eq!(
        decode_ad_reply(
            br#"{"event":"rewarded","kind":"rewarded","placement":"r1","detail":"coins x25"}"#
        ),
        AdReply::Rewarded {
            placement: "r1".into(),
            reward_type: "coins".into(),
            amount: 25
        }
    );
    // Since M8.6 both adapters send explicit fields; `detail` is legacy-only.
    assert_eq!(
        decode_ad_reply(
            br#"{"event":"rewarded","kind":"rewarded","placement":"r1","reward_type":"gems","amount":3}"#
        ),
        AdReply::Rewarded {
            placement: "r1".into(),
            reward_type: "gems".into(),
            amount: 3
        }
    );
    assert_eq!(
        decode_ad_reply(
            br#"{"event":"load_error","kind":"rewarded","placement":"r1","detail":"no fill"}"#
        ),
        AdReply::LoadError {
            kind: "rewarded".into(),
            placement: "r1".into(),
            detail: "no fill".into()
        }
    );
    assert_eq!(
        decode_ad_reply(br#"{"event":"initialized","kind":"init"}"#),
        AdReply::Initialized
    );
    assert_eq!(decode_ad_reply(b"not json"), AdReply::Unknown);
}

#[test]
fn banner_reply_carries_height_px() {
    let reply =
        decode_banner_reply(br#"{"event":"loaded","placement":"home_banner","height_px":132}"#);
    assert_eq!(reply.event, BannerEventKind::Loaded);
    assert_eq!(reply.height_px, 132);
    assert_eq!(reply.placement, "home_banner");

    let failed = decode_banner_reply(
        br#"{"event":"show_error","placement":"home_banner","height_px":0,"detail":"no fill"}"#,
    );
    assert_eq!(failed.event, BannerEventKind::ShowError);
    assert_eq!(failed.detail.as_deref(), Some("no fill"));
}

#[test]
fn consent_replies_decode_both_shapes() {
    assert_eq!(
        decode_consent_reply(br#"{"canRequestAds":true,"privacyOptionsRequired":false}"#),
        ConsentReply::Status {
            can_request_ads: true,
            privacy_options_required: false
        }
    );
    assert_eq!(
        decode_consent_reply(br#"{"error":"form failed","code":3}"#),
        ConsentReply::Error {
            message: "form failed".into(),
            code: 3
        }
    );
}
