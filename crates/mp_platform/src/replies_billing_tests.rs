use super::*;

#[test]
fn restored_purchases_preserve_their_source_even_for_an_empty_list() {
    for (event, source) in [
        ("purchases_updated", PurchaseSource::Update),
        (
            "restore_inapp",
            PurchaseSource::Restore(crate::BillingProductType::InApp),
        ),
        (
            "restore_subs",
            PurchaseSource::Restore(crate::BillingProductType::Subs),
        ),
    ] {
        let payload =
            serde_json::to_vec(&serde_json::json!({"event":event,"responseCode":0,"purchases":[]}))
                .unwrap();
        let expected = BillingReply::Purchases {
            response_code: 0,
            purchases: vec![],
        };
        assert_eq!(decode_billing_reply(&payload), expected);
        assert_eq!(
            decode_billing_reply_with_source(&payload),
            (expected, Some(source))
        );
    }
}

#[test]
fn billing_operation_results_keep_numeric_codes_without_tokens_in_detail() {
    for event in [
        "acknowledge",
        "consume",
        "billing_setup",
        "billing_disconnected",
        "purchase_error",
        "billing_error",
    ] {
        let wire =
            serde_json::json!({"event": event, "responseCode": 6, "detail": "service unavailable"});
        assert_eq!(
            decode_billing_reply(&serde_json::to_vec(&wire).unwrap()),
            BillingReply::Error {
                event: event.into(),
                response_code: 6,
                detail: "service unavailable".into()
            }
        );
        let success = serde_json::json!({"event": event, "responseCode": 0, "detail": ""});
        assert!(matches!(
            decode_billing_reply(&serde_json::to_vec(&success).unwrap()),
            BillingReply::Error {
                response_code: 0,
                ..
            }
        ));
    }
    assert!(matches!(
        decode_billing_reply(br#"{"event":"acknowledge","detail":"failed"}"#),
        BillingReply::Error {
            response_code: 6,
            ..
        }
    ));
}

#[test]
fn billing_replies_decode_products_and_purchases() {
    let products = decode_billing_reply(
        br#"{"event":"product_details","responseCode":0,"products":[{"productId":"coins","type":"inapp","title":"Coins","price":"$1.99"}]}"#,
    );
    assert_eq!(
        products,
        BillingReply::Products {
            response_code: 0,
            products: vec![ProductInfo {
                product_id: "coins".into(),
                product_type: "inapp".into(),
                title: "Coins".into(),
                price: "$1.99".into(),
            }],
        }
    );
    let purchases = decode_billing_reply(
        br#"{"event":"purchases_updated","responseCode":0,"purchases":[{"productId":"coins","purchaseToken":"tok","state":1,"acknowledged":true}]}"#,
    );
    assert_eq!(
        purchases,
        BillingReply::Purchases {
            response_code: 0,
            purchases: vec![PurchaseInfo {
                product_id: "coins".into(),
                purchase_token: "tok".into(),
                state: PurchaseState::Purchased,
                acknowledged: true,
            }],
        }
    );
}

#[test]
fn auth_and_gpgs_op_replies_decode() {
    assert_eq!(
        decode_auth_reply(br#"{"signedIn":true,"playerId":"p1","displayName":"Ada"}"#),
        AuthReply::SignedIn {
            player_id: Some("p1".into()),
            display_name: Some("Ada".into()),
            error: None,
        }
    );
    assert_eq!(
        decode_auth_reply(br#"{"signedIn":false,"error":"cancelled"}"#),
        AuthReply::SignedOut {
            error: Some("cancelled".into())
        }
    );
    let snap =
        decode_gpgs_op_reply(br#"{"op":"snapshot_read","name":"save1","ok":true,"hex":"00ff"}"#);
    assert_eq!(snap.op, "snapshot_read");
    assert!(snap.ok);
    assert_eq!(snap.data, Some(vec![0x00, 0xff]));
    let conflict = decode_gpgs_op_reply(
        br#"{"op":"snapshot_open","name":"save1","ok":false,"conflict":true}"#,
    );
    assert!(conflict.conflict);
    assert!(!conflict.ok);
}

#[test]
fn manual_snapshot_error_preserves_operation_and_name() {
    let reply = decode_gpgs_op_reply(br#"{"op":"snapshot_commit","name":"save1","ok":false,"error":"manual_conflict_resolution_unsupported"}"#);
    assert_eq!(reply.op, "snapshot_commit");
    assert_eq!(reply.name.as_deref(), Some("save1"));
    assert!(!reply.ok && !reply.conflict);
    assert_eq!(
        reply.error.as_deref(),
        Some("manual_conflict_resolution_unsupported")
    );
}

#[test]
fn billing_null_fields_and_is_ok_behave_safely() {
    let reply = decode_billing_reply(
        br#"{"event":"product_details","responseCode":null,"products":null,"detail":null}"#,
    );
    assert!(!reply.is_ok());
    assert!(matches!(
        reply,
        BillingReply::Products {
            response_code: 6,
            ref products
        } if products.is_empty()
    ));

    let ok =
        decode_billing_reply(br#"{"event":"billing_setup","responseCode":0,"detail":"ready"}"#);
    assert!(ok.is_ok());
}

#[test]
fn auth_missing_signed_in_is_unknown_and_corrupt_hex_fails_op() {
    assert_eq!(
        decode_auth_reply(br#"{"error":"pending"}"#),
        AuthReply::Unknown
    );
    let op = decode_gpgs_op_reply(br#"{"op":"snapshot_read","name":"save1","ok":true,"hex":"zz"}"#);
    assert!(!op.ok);
    assert_eq!(op.data, None);
    assert_eq!(op.error.as_deref(), Some("bad_hex"));
}
