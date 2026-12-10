use super::*;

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
