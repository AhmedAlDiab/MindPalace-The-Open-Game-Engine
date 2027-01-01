//! The memory provider owns FIFO state independently of the visible RAM cache.

use mp_platform::storage::StorageReply as Reply;
use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, drain_memory_storage};
use mp_runtime::{GameApp, MemoryStorage, StorageRequest as Request};

fn app(limits: (usize, usize, usize), entries: &[(&str, &[u8])]) -> GameApp {
    let mut storage = MemoryStorage::with_limits(limits.0, limits.1, limits.2);
    for (key, value) in entries {
        storage.set(key, value).unwrap();
    }
    let scene =
        serde_json::from_str(r#"{"name":"fifo","canvas":{"width":64,"height":64}}"#).unwrap();
    GameApp::from_scene_with_initial_storage(scene, 7, None, "main.scene.json", None, storage)
        .unwrap()
}

fn save(key: &str, value: &[u8]) -> Request {
    Request::Save {
        key: key.into(),
        value: value.into(),
    }
}

fn read(key: &str) -> Request {
    Request::Read { key: key.into() }
}

fn delete(key: &str) -> Request {
    Request::Delete { key: key.into() }
}

fn written(key: &str) -> Reply {
    Reply::Written { key: key.into() }
}

fn deleted(key: &str) -> Reply {
    Reply::Deleted { key: key.into() }
}

fn value(key: &str, value: &[u8]) -> Reply {
    Reply::Value {
        key: key.into(),
        value: value.into(),
    }
}

fn quota(key: &str, message: &str) -> Reply {
    Reply::Failed {
        key: Some(key.into()),
        reason: format!("quota: {message}"),
    }
}

fn run(app: &mut GameApp, requests: Vec<Request>, expected: Vec<Reply>, one_slot: bool) {
    let padding = MAX_STORAGE_REPLIES - 1;
    if one_slot {
        // Dispatch real flushes first; hold their completions to budget each turn.
        for _ in 0..expected.len() {
            for _ in 0..padding {
                assert!(app.request_storage(Request::Flush));
            }
            assert_eq!(
                app.take_storage_requests().collect::<Vec<_>>(),
                vec![Request::Flush; padding]
            );
        }
    }
    for request in requests {
        assert!(app.request_storage(request));
    }
    let mut actual = Vec::new();
    for _ in 0..if one_slot { expected.len() } else { 1 } {
        if one_slot {
            for _ in 0..padding {
                app.apply_storage_reply(Reply::Flushed);
            }
            assert_eq!(app.storage_reply_slots_remaining(), 1);
        }
        drain_memory_storage(app);
        if one_slot {
            assert_eq!(app.storage_reply_slots_remaining(), 0);
            for _ in 0..padding {
                assert_eq!(app.take_storage_reply(), Some(Reply::Flushed));
            }
        }
        actual.extend(app.take_storage_reply_batch().into_iter().flatten());
    }
    assert_eq!(actual, expected);
    assert!(app.take_storage_requests().next().is_none());
    assert_eq!(app.dropped_storage_count(), 0);
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

fn ram(app: &GameApp, entries: &[(&str, &[u8])], rejected: u32) {
    let keys: Vec<_> = entries.iter().map(|(key, _)| key.to_string()).collect();
    assert_eq!(app.storage().keys(), keys);
    assert_eq!(app.storage().len(), entries.len());
    let bytes: usize = entries.iter().map(|(_, bytes)| bytes.len()).sum();
    assert_eq!(app.storage().total_bytes(), bytes);
    for (key, bytes) in entries {
        assert_eq!(app.storage().get(key), Some(*bytes));
    }
    assert_eq!(app.storage().rejected_writes(), rejected);
    assert_eq!(app.dropped_storage_count(), 0);
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn fifo_overwrites_at_capacity_survive_single_slot_turns_and_canonical_prefill() {
    for one_slot in [false, true] {
        for (prefill, limits) in [(0, (1, 8, 8)), (255, (256, 1 << 20, 16 << 20))] {
            let mut app = app(limits, &[]);
            for i in 0..prefill {
                app.storage_mut().set(&format!("keep{i}"), b"").unwrap();
            }
            let reason = format!("storage holds {} keys, limit is {}", prefill + 1, limits.0);
            run(
                &mut app,
                vec![save("a", b"A"), save("b", b"B"), save("a", b"C")],
                vec![written("a"), quota("b", &reason), written("a")],
                one_slot,
            );
            assert_eq!(app.storage().get("a"), Some(b"C".as_slice()));
            assert_eq!(app.storage().get("b"), None);
            assert_eq!(app.storage().len(), prefill + 1);
            assert_eq!(app.storage().total_bytes(), 1);
            assert_eq!(app.storage().rejected_writes(), 1);
            for i in 0..prefill {
                assert_eq!(app.storage().get(&format!("keep{i}")), Some(b"".as_slice()));
            }
        }
    }
}

#[test]
fn fifo_read_before_delete_survives_single_slot_turns() {
    for one_slot in [false, true] {
        let mut app = app((1, 8, 8), &[]);
        run(
            &mut app,
            vec![save("a", b"A"), read("a"), delete("a")],
            vec![written("a"), value("a", b"A"), deleted("a")],
            one_slot,
        );
        ram(&app, &[], 0);
    }
}

#[test]
fn fifo_lists_and_deletes_observe_commits_and_release_capacity() {
    for one_slot in [false, true] {
        let mut app = app((2, 8, 8), &[("z", b"Z")]);
        run(
            &mut app,
            vec![save("a", b"A"), Request::List, delete("a"), Request::List],
            vec![
                written("a"),
                Reply::Keys(vec!["a".into(), "z".into()]),
                deleted("a"),
                Reply::Keys(vec!["z".into()]),
            ],
            one_slot,
        );
        ram(&app, &[("z", b"Z")], 0);
        let mut app = self::app((1, 8, 8), &[("a", b"A")]);
        run(
            &mut app,
            vec![delete("a"), read("a"), save("a", b"C")],
            vec![
                deleted("a"),
                Reply::Missing { key: "a".into() },
                written("a"),
            ],
            one_slot,
        );
        ram(&app, &[("a", b"C")], 0);
        run(
            &mut app,
            vec![delete("a"), save("b", b"B"), save("a", b"C")],
            vec![
                deleted("a"),
                written("b"),
                quota("a", "storage holds 1 keys, limit is 1"),
            ],
            one_slot,
        );
        ram(&app, &[("b", b"B")], 1);
    }
}

#[test]
fn fifo_byte_quota_empty_replacement_and_invalid_writes_are_atomic() {
    let mut app = app((2, 3, 4), &[]);
    run(
        &mut app,
        vec![
            save("a", b"ABC"),
            save("b", b"DE"),
            save("a", b""),
            save("b", b"DE"),
            save("a", b""),
            save("../bad", b"X"),
            save("a", b"FOUR"),
            read("a"),
            read("b"),
        ],
        vec![
            written("a"),
            quota("b", "storage would hold 5 bytes, limit is 4"),
            written("a"),
            written("b"),
            written("a"),
            Reply::BadPayload {
                key: Some("../bad".into()),
            },
            quota("a", "value for `a` is 4 bytes, limit is 3"),
            value("a", b""),
            value("b", b"DE"),
        ],
        false,
    );
    ram(&app, &[("a", b""), ("b", b"DE")], 2);
}

#[test]
fn ram_edits_and_replacements_preserve_admitted_guards_and_captured_limits() {
    for (limits, reason) in [
        ((1, 8, 8), "storage holds 1 keys, limit is 1"),
        ((2, 1, 8), "value for `b` is 2 bytes, limit is 1"),
        ((2, 8, 1), "storage would hold 3 bytes, limit is 1"),
    ] {
        for replacement in ["edit", "fresh", "clone"] {
            let mut app = app(limits, &[]);
            assert!(app.request_storage(save("a", b"A")));
            assert!(app.request_storage(read("a")));
            match replacement {
                "edit" => app.storage_mut().set("a", b"R").unwrap(),
                "fresh" => {
                    let mut fresh = MemoryStorage::with_limits(2, 16, 32);
                    fresh.set("a", b"R").unwrap();
                    *app.storage_mut() = fresh;
                }
                _ => {
                    app.storage_mut().set("a", b"R").unwrap();
                    *app.storage_mut() = app.storage().clone();
                }
            }
            run(
                &mut app,
                vec![],
                vec![written("a"), value("a", b"A")],
                false,
            );
            ram(&app, &[("a", b"R")], 0);
            run(
                &mut app,
                vec![save("b", b"BB"), read("a")],
                vec![quota("b", reason), value("a", b"A")],
                false,
            );
            ram(&app, &[("a", b"A")], 1);
        }
    }
}

#[test]
fn backend_success_survives_cache_quota_failure_and_poll_never_retries() {
    let mut app = app((2, 8, 8), &[]);
    run(
        &mut app,
        vec![Request::List],
        vec![Reply::Keys(vec![])],
        false,
    );
    let mut small = MemoryStorage::with_limits(1, 1, 1);
    small.set("x", b"X").unwrap();
    *app.storage_mut() = small;
    assert!(app.request_storage(save("a", b"A")));
    drain_memory_storage(&mut app);
    ram(&app, &[("x", b"X")], 1);
    assert!(app.request_storage(read("a")));
    drain_memory_storage(&mut app);
    ram(&app, &[("x", b"X")], 2);
    app.storage_mut().remove("x").unwrap();
    assert_eq!(app.take_storage_reply(), Some(written("a")));
    assert_eq!(app.take_storage_reply(), Some(value("a", b"A")));
    assert_eq!(app.take_storage_reply(), None);
    ram(&app, &[], 2);
}
