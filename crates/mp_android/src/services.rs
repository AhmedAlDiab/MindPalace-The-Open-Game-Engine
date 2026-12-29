//! Payload builders for the JNI `EngineShim` wire protocol.
//!
//! These helpers are platform-neutral so they can be unit-tested on the host.
//! The Android dispatcher lives in `crate::jni` and is only linked on Android.

use mp_platform::{
    BillingProductType, HapticKind, HapticPrimitive, MessageId, SnapshotConflictPolicy,
};
use serde_json::json;

/// Encode a haptic command payload: exactly one byte.
pub fn haptic_payload(kind: HapticKind) -> [u8; 1] {
    [kind.to_byte()]
}

/// Encode a haptic primitive payload: `[primitive, intensity]`.
///
/// Intensity is quantised to one byte so the wire stays fixed-size. Java maps
/// the byte back to `0.0..=1.0` by dividing by 255.
pub fn haptic_primitive_payload(primitive: HapticPrimitive, intensity: f32) -> [u8; 2] {
    let scaled = (intensity.clamp(0.0, 1.0) * 255.0).round() as u8;
    [primitive.to_byte(), scaled]
}

/// Encode a UTF-8 core string payload (OpenUrl/Toast).
pub fn string_payload(value: &str) -> Vec<u8> {
    value.as_bytes().to_vec()
}

pub fn ad_placement_payload(placement: &str) -> Vec<u8> {
    json!({ "placement": placement }).to_string().into_bytes()
}

/// Native overlay placement, physical pixel rectangle, and dark/light theme.
pub fn ad_native_payload(placement: &str, rect: [i32; 4], dark: bool) -> Vec<u8> {
    json!({ "placement": placement, "rect": rect, "dark": dark })
        .to_string()
        .into_bytes()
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

/// `{}` for the UMP consent commands: the JVM owns the activity.
pub fn consent_payload() -> Vec<u8> {
    b"{}".to_vec()
}

/// `{"name":"<name>","create":<bool>}` for snapshot open.
pub fn gpgs_snapshot_open_payload(name: &str, create: bool) -> Vec<u8> {
    json!({ "name": name, "create": create })
        .to_string()
        .into_bytes()
}

/// `{"name":"<name>"}` for snapshot read.
pub fn gpgs_snapshot_read_payload(name: &str) -> Vec<u8> {
    json!({ "name": name }).to_string().into_bytes()
}

/// `{"name":"<name>","create":<bool>}` fits within the JNI payload limit.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn gpgs_snapshot_open_fits(name: &str, create: bool) -> bool {
    gpgs_snapshot_open_payload(name, create).len() <= crate::session::MAX_JNI_PAYLOAD
}

/// `{"name":"<name>"}` fits within the JNI payload limit.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn gpgs_snapshot_read_fits(name: &str) -> bool {
    gpgs_snapshot_read_payload(name).len() <= crate::session::MAX_JNI_PAYLOAD
}

/// `{"name":"<name>","hex":"<hex>","policy":"<policy>"}` for commit.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn gpgs_snapshot_commit_fits(
    name: &str,
    value_len: usize,
    policy: SnapshotConflictPolicy,
) -> bool {
    let base_len = gpgs_snapshot_commit_payload(name, &[], policy).len();
    value_len
        .checked_mul(2)
        .and_then(|hex_len| base_len.checked_add(hex_len))
        .is_some_and(|len| len <= crate::session::MAX_JNI_PAYLOAD)
}

/// `{"name":"<name>","hex":"<hex>","policy":"<policy>"}` for commit.
pub fn gpgs_snapshot_commit_payload(
    name: &str,
    value: &[u8],
    policy: SnapshotConflictPolicy,
) -> Vec<u8> {
    json!({ "name": name, "hex": mp_platform::to_hex(value), "policy": policy.as_str() })
        .to_string()
        .into_bytes()
}

/// `{}` for a flush: the single-thread executor preserves write order.
pub fn storage_flush_payload() -> Vec<u8> {
    b"{}".to_vec()
}

/// `{"key":"<key>"}` for read/delete.
pub fn storage_key_payload(key: &str) -> Vec<u8> {
    json!({ "key": key }).to_string().into_bytes()
}

/// `{"key":"<key>","hex":"<hex>"}` for write.
/// Validated ASCII keys need no escaping; the compact JSON wrapper is 19 bytes.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn storage_value_fits(key: &str, value_len: usize) -> bool {
    mp_platform::validate_key(key).is_ok()
        && value_len
            .checked_mul(2)
            .and_then(|hex_len| hex_len.checked_add(key.len()))
            .and_then(|len| len.checked_add(19))
            .is_some_and(|len| len <= crate::session::MAX_JNI_PAYLOAD)
}

/// `{"key":"<key>","hex":"<hex>"}` for write.
pub fn storage_value_payload(key: &str, value: &[u8]) -> Vec<u8> {
    json!({ "key": key, "hex": mp_platform::to_hex(value) })
        .to_string()
        .into_bytes()
}

/// Synthesize an immediate failure reply for awaited storage and snapshot
/// commands when the JNI bridge is unavailable or a dispatch fails.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn bridge_unavailable_reply(
    id: MessageId,
    payload: &[u8],
) -> Option<mp_platform::PlatformEvent> {
    let key = || {
        serde_json::from_slice::<serde_json::Value>(payload)
            .ok()
            .and_then(|v| v.get("key").and_then(|k| k.as_str()).map(str::to_owned))
    };
    let name = || {
        serde_json::from_slice::<serde_json::Value>(payload)
            .ok()
            .and_then(|v| v.get("name").and_then(|k| k.as_str()).map(str::to_owned))
    };
    match id {
        MessageId::STORAGE_READ | MessageId::STORAGE_WRITE | MessageId::STORAGE_DELETE => {
            let reply = match key() {
                Some(k) => json!({ "key": k, "error": "io", "detail": "bridge_unavailable" }),
                None => json!({ "error": "io", "detail": "bridge_unavailable" }),
            };
            Some(mp_platform::PlatformEvent::StorageEvent(
                reply.to_string().into_bytes(),
            ))
        }
        MessageId::STORAGE_LIST | MessageId::STORAGE_FLUSH => {
            Some(mp_platform::PlatformEvent::StorageEvent(
                json!({ "error": "io", "detail": "bridge_unavailable" })
                    .to_string()
                    .into_bytes(),
            ))
        }
        MessageId::GPGS_SNAPSHOT_OPEN => {
            let reply = json!({
                "op": "snapshot_open",
                "name": name().unwrap_or_default(),
                "ok": false,
                "error": "bridge_unavailable",
            });
            Some(mp_platform::PlatformEvent::OpResult(
                reply.to_string().into_bytes(),
            ))
        }
        MessageId::GPGS_SNAPSHOT_READ => {
            let reply = json!({
                "op": "snapshot_read",
                "name": name().unwrap_or_default(),
                "ok": false,
                "error": "bridge_unavailable",
            });
            Some(mp_platform::PlatformEvent::OpResult(
                reply.to_string().into_bytes(),
            ))
        }
        MessageId::GPGS_SNAPSHOT_COMMIT => {
            let reply = json!({
                "op": "snapshot_commit",
                "name": name().unwrap_or_default(),
                "ok": false,
                "error": "bridge_unavailable",
            });
            Some(mp_platform::PlatformEvent::OpResult(
                reply.to_string().into_bytes(),
            ))
        }
        _ => None,
    }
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
    fn storage_save_accepts_exact_wire_limit_and_rejects_overflow() {
        let key = "a";
        let limit = crate::session::MAX_JNI_PAYLOAD;
        let value_len = (limit - 19 - key.len()) / 2;
        assert!(storage_value_fits(key, value_len));
        assert_eq!(storage_value_payload(key, &vec![0; value_len]).len(), limit);
        assert!(!storage_value_fits(key, value_len + 1));
        assert!(!storage_value_fits(key, usize::MAX));
        assert!(!storage_value_fits("../invalid", 0));
    }

    #[test]
    fn snapshot_commit_fits_checks_exact_limit_and_overflow() {
        let policy = SnapshotConflictPolicy::MostRecentlyModified;
        for name in ["save1", "save\"1\\slot\n"] {
            let base_len = gpgs_snapshot_commit_payload(name, &[], policy).len();
            let max_bytes = (crate::session::MAX_JNI_PAYLOAD - base_len) / 2;
            assert!(gpgs_snapshot_commit_fits(name, max_bytes, policy));
            assert_eq!(
                gpgs_snapshot_commit_payload(name, &vec![0; max_bytes], policy).len(),
                base_len + max_bytes * 2
            );
            assert!(
                gpgs_snapshot_commit_payload(name, &vec![0; max_bytes], policy).len()
                    <= crate::session::MAX_JNI_PAYLOAD
            );
            assert!(!gpgs_snapshot_commit_fits(name, max_bytes + 1, policy));
            assert!(!gpgs_snapshot_commit_fits(name, usize::MAX, policy));
        }
        assert!(gpgs_snapshot_open_fits("save1", true));
        assert!(gpgs_snapshot_read_fits("save1"));
        let too_long = "x".repeat(crate::session::MAX_JNI_PAYLOAD);
        assert!(!gpgs_snapshot_open_fits(&too_long, false));
        assert!(!gpgs_snapshot_read_fits(&too_long));
    }

    #[test]
    fn oversized_save_rejection_routes_as_keyed_value_too_large() {
        let router = crate::router::Router::new();
        let key = "slot";
        assert!(!storage_value_fits(key, crate::session::MAX_JNI_PAYLOAD));
        let reply = json!({ "key": key, "error": "value_too_large" }).to_string();
        assert!(router.push(mp_platform::PlatformEvent::StorageEvent(reply.into_bytes())));
        let Some(mp_platform::PlatformEvent::StorageEvent(reply)) = router.poll() else {
            panic!("missing storage rejection");
        };
        assert_eq!(
            mp_platform::decode_reply(&reply),
            mp_platform::StorageReply::Failed {
                key: Some(key.into()),
                reason: "value_too_large".into(),
            }
        );
    }

    #[test]
    fn oversized_save_rejection_routes_as_keyed_bad_payload() {
        let router = crate::router::Router::new();
        let key = "slot";
        assert!(!storage_value_fits(key, crate::session::MAX_JNI_PAYLOAD));
        let reply = json!({ "key": key, "error": "bad_payload" }).to_string();
        assert!(router.push(mp_platform::PlatformEvent::StorageEvent(reply.into_bytes())));
        let Some(mp_platform::PlatformEvent::StorageEvent(reply)) = router.poll() else {
            panic!("missing storage rejection");
        };
        assert_eq!(
            mp_platform::decode_reply(&reply),
            mp_platform::StorageReply::BadPayload {
                key: Some(key.into())
            }
        );
    }

    #[test]
    fn payloads_match_wire_contract() {
        assert_eq!(haptic_payload(HapticKind::Heavy), [2]);
        assert_eq!(
            haptic_primitive_payload(HapticPrimitive::HeavyImpact, 1.0),
            [4, 255]
        );
        assert_eq!(haptic_primitive_payload(HapticPrimitive::Tick, 0.0), [0, 0]);
        // Out-of-range intensity clamps instead of wrapping the byte.
        assert_eq!(
            haptic_primitive_payload(HapticPrimitive::Thud, 2.0),
            [3, 255]
        );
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
        for (product_type, wire_type) in [
            (BillingProductType::InApp, "inapp"),
            (BillingProductType::Subs, "subs"),
        ] {
            assert_eq!(
                as_json(&billing_purchase_payload(product_type, "item")),
                json!({ "type": wire_type, "id": "item" })
            );
        }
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
        assert_eq!(as_json(&storage_flush_payload()), json!({}));
        assert_eq!(
            as_json(&storage_value_payload("slot1", &[0x00, 0xff])),
            json!({ "key": "slot1", "hex": "00ff" })
        );
        assert_eq!(as_json(&consent_payload()), json!({}));
        assert_eq!(
            as_json(&gpgs_snapshot_open_payload("slot1", true)),
            json!({ "name": "slot1", "create": true })
        );
        assert_eq!(
            as_json(&gpgs_snapshot_read_payload("slot1")),
            json!({ "name": "slot1" })
        );
        assert_eq!(
            as_json(&gpgs_snapshot_commit_payload(
                "slot1",
                &[0x01, 0xab],
                SnapshotConflictPolicy::LongestPlaytime
            )),
            json!({ "name": "slot1", "hex": "01ab", "policy": "longest_playtime" })
        );
        let (id, payload) = command(MessageId::HAPTIC, &haptic_payload(HapticKind::Light));
        assert_eq!(id, MessageId::HAPTIC);
        assert_eq!(payload, vec![0]);
    }

    #[test]
    fn consent_and_snapshot_ids_are_locked() {
        assert_eq!(MessageId::CONSENT_REQUEST.raw(), 0x0014);
        assert_eq!(MessageId::CONSENT_STATUS.raw(), 0x0015);
        assert_eq!(MessageId::CONSENT_PRIVACY_OPTIONS.raw(), 0x0016);
        assert_eq!(MessageId::CONSENT_EVENT.raw(), 0x0017);
        assert_eq!(MessageId::GPGS_SNAPSHOT_OPEN.raw(), 0x0038);
        assert_eq!(MessageId::GPGS_SNAPSHOT_READ.raw(), 0x0039);
        assert_eq!(MessageId::GPGS_SNAPSHOT_COMMIT.raw(), 0x003A);
        assert_eq!(MessageId::GPGS_OP_RESULT.raw(), 0x003F);
        assert_eq!(SnapshotConflictPolicy::Manual.as_str(), "manual");
    }

    #[test]
    fn bridge_unavailable_synthesizes_storage_and_snapshot_replies() {
        let router = crate::router::Router::new();
        for id in [
            MessageId::STORAGE_READ,
            MessageId::STORAGE_WRITE,
            MessageId::STORAGE_DELETE,
        ] {
            let event = bridge_unavailable_reply(id, &storage_key_payload("slot_a"))
                .expect("expected storage reply");
            assert!(router.push(event));
            let Some(mp_platform::PlatformEvent::StorageEvent(bytes)) = router.poll() else {
                panic!("missing StorageEvent");
            };
            assert_eq!(
                mp_platform::decode_reply(&bytes),
                mp_platform::StorageReply::Failed {
                    key: Some("slot_a".into()),
                    reason: "io: bridge_unavailable".into(),
                }
            );
        }
        for id in [MessageId::STORAGE_LIST, MessageId::STORAGE_FLUSH] {
            let event = bridge_unavailable_reply(id, b"{}").expect("expected storage reply");
            assert!(router.push(event));
            let Some(mp_platform::PlatformEvent::StorageEvent(bytes)) = router.poll() else {
                panic!("missing StorageEvent");
            };
            assert_eq!(
                mp_platform::decode_reply(&bytes),
                mp_platform::StorageReply::Failed {
                    key: None,
                    reason: "io: bridge_unavailable".into(),
                }
            );
        }
        for (id, op) in [
            (MessageId::GPGS_SNAPSHOT_OPEN, "snapshot_open"),
            (MessageId::GPGS_SNAPSHOT_READ, "snapshot_read"),
            (MessageId::GPGS_SNAPSHOT_COMMIT, "snapshot_commit"),
        ] {
            let event = bridge_unavailable_reply(id, &gpgs_snapshot_read_payload("cloud_1"))
                .expect("expected OpResult reply");
            let mp_platform::PlatformEvent::OpResult(bytes) = event else {
                panic!("expected OpResult");
            };
            let parsed = as_json(&bytes);
            assert_eq!(parsed["op"], op);
            assert_eq!(parsed["name"], "cloud_1");
            assert_eq!(parsed["ok"], false);
            assert_eq!(parsed["error"], "bridge_unavailable");
        }
        assert!(bridge_unavailable_reply(MessageId::HAPTIC, &[0]).is_none());
    }
}
