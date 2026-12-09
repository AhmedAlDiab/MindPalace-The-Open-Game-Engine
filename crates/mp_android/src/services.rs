//! Payload builders for the JNI `EngineShim` wire protocol.
//!
//! These helpers are platform-neutral so they can be unit-tested on the host.
//! The Android dispatcher lives in `crate::jni` and is only linked on Android.

use mp_platform::{BillingProductType, HapticKind, MessageId};
use serde_json::json;

/// Encode a haptic command payload: exactly one byte.
pub fn haptic_payload(kind: HapticKind) -> [u8; 1] {
    [kind.to_byte()]
}

/// Encode a UTF-8 core string payload (OpenUrl/Toast).
pub fn string_payload(value: &str) -> Vec<u8> {
    value.as_bytes().to_vec()
}

pub fn ad_placement_payload(placement: &str) -> Vec<u8> {
    json!({ "placement": placement }).to_string().into_bytes()
}

pub fn billing_query_payload(product_type: BillingProductType, product_ids: &[&str]) -> Vec<u8> {
    json!({ "type": product_type.as_str(), "ids": product_ids })
        .to_string()
        .into_bytes()
}

pub fn billing_purchase_payload(product_type: BillingProductType, product_id: &str) -> Vec<u8> {
    json!({ "type": product_type.as_str(), "id": product_id })
        .to_string()
        .into_bytes()
}

pub fn billing_token_payload(token: &str) -> Vec<u8> {
    json!({ "token": token }).to_string().into_bytes()
}

pub fn billing_restore_payload() -> Vec<u8> {
    b"{}".to_vec()
}

pub fn gpgs_achievement_payload(id: &str, steps: Option<u32>) -> Vec<u8> {
    match steps {
        Some(steps) => json!({ "id": id, "steps": steps }).to_string().into_bytes(),
        None => json!({ "id": id }).to_string().into_bytes(),
    }
}

pub fn gpgs_score_payload(leaderboard_id: &str, score: i64) -> Vec<u8> {
    json!({ "leaderboardId": leaderboard_id, "score": score })
        .to_string()
        .into_bytes()
}

pub fn gpgs_leaderboard_payload(leaderboard_id: Option<&str>) -> Vec<u8> {
    match leaderboard_id {
        Some(id) => json!({ "leaderboardId": id }).to_string().into_bytes(),
        None => b"{}".to_vec(),
    }
}

pub fn gpgs_event_payload(event_id: &str, amount: u64) -> Vec<u8> {
    json!({ "eventId": event_id, "amount": amount })
        .to_string()
        .into_bytes()
}

/// `{"key":"<key>"}` for read/delete.
pub fn storage_key_payload(key: &str) -> Vec<u8> {
    json!({ "key": key }).to_string().into_bytes()
}

/// `{"key":"<key>","hex":"<hex>"}` for write.
pub fn storage_value_payload(key: &str, value: &[u8]) -> Vec<u8> {
    json!({ "key": key, "hex": mp_platform::to_hex(value) })
        .to_string()
        .into_bytes()
}

/// Message ID paired with an encoded payload, for tests and dispatch logs.
pub fn command(id: MessageId, payload: &[u8]) -> (MessageId, Vec<u8>) {
    (id, payload.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn as_json(bytes: &[u8]) -> serde_json::Value {
        serde_json::from_slice(bytes).expect("payload must be valid JSON")
    }

    #[test]
    fn payloads_match_wire_contract() {
        assert_eq!(haptic_payload(HapticKind::Heavy), [2]);
        assert_eq!(string_payload("https://x"), b"https://x".to_vec());
        assert_eq!(
            as_json(&ad_placement_payload("home")),
            json!({ "placement": "home" })
        );
        assert_eq!(
            as_json(&billing_query_payload(
                BillingProductType::InApp,
                &["coin_pack"]
            )),
            json!({ "type": "inapp", "ids": ["coin_pack"] })
        );
        assert_eq!(
            as_json(&billing_purchase_payload(
                BillingProductType::Subscription,
                "sub1"
            )),
            json!({ "type": "subs", "id": "sub1" })
        );
        assert_eq!(
            as_json(&billing_token_payload("tok")),
            json!({ "token": "tok" })
        );
        assert_eq!(as_json(&billing_restore_payload()), json!({}));
        assert_eq!(
            as_json(&gpgs_achievement_payload("ach1", Some(5))),
            json!({ "id": "ach1", "steps": 5 })
        );
        assert_eq!(
            as_json(&gpgs_score_payload("lb", 42)),
            json!({ "leaderboardId": "lb", "score": 42 })
        );
        assert_eq!(
            as_json(&gpgs_leaderboard_payload(Some("lb"))),
            json!({ "leaderboardId": "lb" })
        );
        assert_eq!(as_json(&gpgs_leaderboard_payload(None)), json!({}));
        assert_eq!(
            as_json(&gpgs_event_payload("evt", 7)),
            json!({ "eventId": "evt", "amount": 7 })
        );
        assert_eq!(
            as_json(&storage_key_payload("slot1")),
            json!({ "key": "slot1" })
        );
        assert_eq!(
            as_json(&storage_value_payload("slot1", &[0x00, 0xff])),
            json!({ "key": "slot1", "hex": "00ff" })
        );
        let (id, payload) = command(MessageId::HAPTIC, &haptic_payload(HapticKind::Light));
        assert_eq!(id, MessageId::HAPTIC);
        assert_eq!(payload, vec![0]);
    }
}
