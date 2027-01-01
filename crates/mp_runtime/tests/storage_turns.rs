//! Bounded host turns and private unkeyed reply ownership.

use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
use mp_runtime::host_requests::{
    MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS, drain_memory_storage, drain_storage,
};
use mp_runtime::{GameApp, MemoryStorage, StorageRequest};

fn app() -> GameApp {
    let scene =
        serde_json::from_str(r#"{"name":"turns","canvas":{"width":64,"height":64}}"#).unwrap();
    GameApp::from_scene(scene, 7).unwrap()
}

#[test]
fn batches_clamp_to_free_slots_and_preserve_deferred_fifo() {
    let mut app = app();
    for _ in 0..MAX_STORAGE_REPLIES - 1 {
        app.apply_storage_reply(StorageReply::Flushed);
    }
    for _ in 0..MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Flush));
    }
    assert!(!app.request_script_storage_flush());
    assert_eq!(app.storage_reply_slots_remaining(), 1);
    assert!(
        app.take_storage_request_batch(0)
            .iter()
            .all(Option::is_none)
    );
    let batch = app.take_storage_request_batch(usize::MAX);
    assert_eq!(batch.into_iter().flatten().count(), 1);
    app.apply_storage_reply(StorageReply::Flushed);
    assert_eq!(app.storage_reply_slots_remaining(), 0);
    drain_memory_storage(&mut app);
    assert!(
        app.take_storage_request_batch(16)
            .iter()
            .all(Option::is_none)
    );
    assert_eq!(app.dropped_storage_reply_count(), 0);
    assert_eq!(
        app.take_storage_reply_batch().into_iter().flatten().count(),
        16
    );
    assert_eq!(app.storage_reply_slots_remaining(), 16);
    assert!(app.request_storage(StorageRequest::List));
    let batch = app.take_storage_request_batch(usize::MAX);
    assert_eq!(batch.iter().flatten().count(), 16);
    assert!(
        batch[..15]
            .iter()
            .all(|request| *request == Some(StorageRequest::Flush))
    );
    assert_eq!(batch[15], Some(StorageRequest::List));
    assert!(app.request_script_storage_flush());
    for request in batch.into_iter().flatten() {
        app.apply_storage_reply(match request {
            StorageRequest::List => StorageReply::Keys(Vec::new()),
            _ => StorageReply::Flushed,
        });
    }
    assert_eq!(
        app.take_storage_reply_batch().into_iter().flatten().count(),
        16
    );
    assert!(app.take_script_storage_reply().is_none());
    drain_memory_storage(&mut app);
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
}

#[test]
fn direct_iterator_dispatches_only_consumed_origins() {
    let mut app = app();
    assert!(app.request_storage(StorageRequest::List));
    assert!(app.request_script_storage_flush());
    assert_eq!(
        app.take_storage_requests().next(),
        Some(StorageRequest::List)
    );
    app.apply_storage_reply(StorageReply::ListFailed);
    assert!(app.take_script_storage_reply().is_none());
    assert_eq!(
        app.take_storage_reply_batch()[0],
        Some(StorageReply::ListFailed)
    );
    assert_eq!(
        app.take_storage_requests().next(),
        Some(StorageRequest::Flush)
    );
    app.apply_storage_reply(StorageReply::Failed {
        key: None,
        reason: "io: flush".into(),
    });
    assert!(matches!(
        app.take_script_storage_reply(),
        Some(StorageReply::Failed { key: None, .. })
    ));
}

#[test]
fn interleaved_unkeyed_success_and_failures_keep_host_ownership() {
    let mut app = app();
    for host in [
        StorageRequest::List,
        StorageRequest::Flush,
        StorageRequest::List,
        StorageRequest::Flush,
    ] {
        assert!(app.request_storage(host));
        assert!(app.request_script_storage_flush());
    }
    assert_eq!(app.take_storage_requests().count(), 8);
    let failure = || StorageReply::Failed {
        key: None,
        reason: "io: denied".into(),
    };
    let replies = [
        StorageReply::Keys(vec!["host".into()]),
        StorageReply::Flushed,
        StorageReply::Flushed,
        failure(),
        StorageReply::ListFailed,
        StorageReply::BadPayload { key: None },
        failure(),
        StorageReply::Flushed,
    ];
    for reply in replies {
        app.apply_storage_reply(reply);
    }
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
    assert_eq!(app.take_script_storage_reply(), Some(failure()));
    assert_eq!(
        app.take_script_storage_reply(),
        Some(StorageReply::BadPayload { key: None })
    );
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
    assert_eq!(app.take_script_storage_reply(), None);
    let host: Vec<_> = app
        .take_storage_reply_batch()
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(
        host,
        vec![
            StorageReply::Keys(vec!["host".into()]),
            StorageReply::Flushed,
            StorageReply::ListFailed,
            failure()
        ]
    );
}

#[test]
fn ledger_reserves_queued_and_inflight_without_eviction() {
    let mut app = app();
    for _ in 0..3 {
        for _ in 0..16 {
            assert!(app.request_script_storage_flush());
        }
        assert_eq!(app.take_storage_requests().count(), 16);
    }
    for _ in 0..16 {
        assert!(app.request_storage(StorageRequest::List));
    }
    assert!(!app.request_script_storage_flush());
    assert_eq!(app.take_storage_requests().count(), 16);
    assert!(!app.request_script_storage_flush());
    assert!(!app.request_storage(StorageRequest::List));
    for _ in 0..3 {
        for _ in 0..16 {
            app.apply_storage_reply(StorageReply::Flushed);
        }
        for _ in 0..16 {
            assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
        }
    }
    for _ in 0..16 {
        app.apply_storage_reply(StorageReply::ListFailed);
    }
    assert!(app.take_script_storage_reply().is_none());
    assert!(app.request_script_storage_flush());
    // Taking an already-owned reply snapshot must not consume the new flush origin.
    assert_eq!(
        app.take_storage_reply_batch().into_iter().flatten().count(),
        16
    );
    assert_eq!(app.take_storage_requests().count(), 1);
    app.apply_storage_reply(StorageReply::Flushed);
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn memory_mutations_and_pending_order_survive_bounded_turns() {
    let mut app = app();
    app.storage_mut().set("script.k", b"old").unwrap();
    assert!(app.request_storage(StorageRequest::Read {
        key: "script.k".into()
    }));
    assert!(app.request_storage(StorageRequest::Delete {
        key: "script.k".into()
    }));
    assert!(app.request_storage(StorageRequest::Save {
        key: "script.k".into(),
        value: b"new".to_vec()
    }));
    app.storage_mut().set("script.k", b"new").unwrap();
    for _ in 0..15 {
        app.apply_storage_reply(StorageReply::Flushed);
    }
    drain_memory_storage(&mut app);
    assert_eq!(app.storage().get("script.k"), Some(b"new".as_slice()));
    app.take_storage_reply_batch();
    for _ in 0..15 {
        app.apply_storage_reply(StorageReply::Flushed);
    }
    drain_memory_storage(&mut app);
    // The older delete is serviced alone; the newer optimistic save stays visible.
    assert_eq!(app.storage().get("script.k"), Some(b"new".as_slice()));
    app.take_storage_reply_batch();
    drain_memory_storage(&mut app);
    assert_eq!(app.storage().get("script.k"), Some(b"new".as_slice()));
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn immutable_memory_mutations_are_unsupported_and_reads_stay_borrowed() {
    let mut memory = MemoryStorage::with_limits(1, 4, 4);
    memory.set("k", b"data").unwrap();
    let borrowed = memory.get("k").unwrap();
    assert_eq!(memory.save("k", b"no"), Err(StorageError::Unsupported));
    assert_eq!(memory.delete("k"), Err(StorageError::Unsupported));
    assert_eq!(memory.get("k").unwrap().as_ptr(), borrowed.as_ptr());
    assert_eq!(memory.read("k").unwrap(), b"data");
    let mut app = app();
    assert!(app.request_storage(StorageRequest::Read { key: "k".into() }));
    assert!(app.request_script_storage_flush());
    drain_storage(&mut app, &memory);
    assert_eq!(app.storage().get("k"), Some(b"data".as_slice()));
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
}
