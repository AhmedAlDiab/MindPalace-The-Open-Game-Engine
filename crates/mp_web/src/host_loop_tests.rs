//! Host tests for the shared browser loop, storage turns, flushes, and fallback semantics.

use mp_platform::storage::browser::BrowserStorage;
use mp_platform::storage::{MAX_VALUE_BYTES, StorageError, StorageReply, SyncStorage};
use mp_runtime::StorageRequest;
use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS};

use super::test_support::{
    MockBrowserBacking, MockStoragePort, empty_source, test_manifest, test_scene,
};
use super::*;
use crate::host_storage::{
    flush_storage_hidden, flush_storage_unload, hydrate_browser_storage, pump_storage_turn,
};

#[test]
fn hybrid_step_and_storage_pump_advance_deterministically_without_requeue_spin() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("hybrid.test", Ok(true), backing.clone());
    let manifest = test_manifest(false);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing.clone()).unwrap();
    let mut app =
        build_web_app(test_scene(), &manifest, empty_source(), None, initial, true).unwrap();
    finish_web_app_init(&mut app).unwrap();

    let mut frame = FrameState::new();
    assert_eq!(frame.begin_frame(1000.0), 0.0);
    let delta = frame.begin_frame(1250.0);
    assert_eq!(delta, MAX_FRAME_DELTA);
    let mut callbacks = 0usize;
    let stepped = frame
        .step_fixed(&mut app, delta, 4, || callbacks += 1)
        .unwrap();
    assert_eq!((stepped, callbacks, app.tick()), (4, 4, 4));
    assert_eq!(frame.begin_frame(3000.0), 0.0);

    assert!(app.request_storage(StorageRequest::Save {
        key: "k".into(),
        value: b"v1".to_vec(),
    }));
    assert!(app.request_storage(StorageRequest::Read { key: "k".into() }));
    assert!(app.request_storage(StorageRequest::List));
    assert!(app.request_storage(StorageRequest::Flush));
    pump_storage_turn(&mut app, &port).unwrap();
    assert_eq!(
        app.take_storage_reply_batch()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
        vec![
            StorageReply::Written { key: "k".into() },
            StorageReply::Value {
                key: "k".into(),
                value: b"v1".to_vec(),
            },
            StorageReply::Keys(vec!["k".into()]),
            StorageReply::Flushed,
        ]
    );
    // Requeued follow-up work waits for the next turn rather than spinning inline.
    assert!(app.request_storage(StorageRequest::Delete { key: "k".into() }));
    assert_eq!(
        BrowserStorage::new("hybrid.test", backing.clone())
            .read("k")
            .unwrap(),
        b"v1"
    );
    pump_storage_turn(&mut app, &port).unwrap();
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Deleted { key: "k".into() })
    );
    assert_eq!(
        BrowserStorage::new("hybrid.test", backing).read("k"),
        Err(StorageError::NotFound)
    );
}

#[test]
fn hybrid_hydration_save_flush_restart_and_origin_isolation() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("hybrid.test", Ok(true), backing.clone());
    let manifest = test_manifest(false);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing.clone()).unwrap();
    let mut app =
        build_web_app(test_scene(), &manifest, empty_source(), None, initial, true).unwrap();
    finish_web_app_init(&mut app).unwrap();

    // Unread host reply survives hide flush and script polling cannot consume it.
    assert!(app.request_storage(StorageRequest::List));
    pump_storage_turn(&mut app, &port).unwrap();
    assert!(app.request_script_storage_flush());
    flush_storage_hidden(&mut app, &port).unwrap();
    assert_eq!(backing.flush_count(), 1);
    assert!(app.request_storage(StorageRequest::Save {
        key: "h".into(),
        value: b"1".to_vec(),
    }));
    pump_storage_turn(&mut app, &port).unwrap();
    assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Keys(Vec::new()))
    );
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Written { key: "h".into() })
    );

    // Full reply backlog + full request queue both flush cleanly on terminal unload.
    for index in 0..MAX_STORAGE_REPLIES {
        app.apply_storage_reply(StorageReply::Written {
            key: format!("old{index}"),
        });
    }
    for index in 0..MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Save {
            key: format!("k{index}"),
            value: vec![index as u8],
        }));
    }
    flush_storage_unload(&mut app, &port).unwrap();
    assert_eq!(backing.flush_count(), 2);

    let restarted = hydrate_browser_storage(&port.namespace, &port.probe, backing).unwrap();
    let mut fresh = build_web_app(
        test_scene(),
        &manifest,
        empty_source(),
        None,
        restarted,
        true,
    )
    .unwrap();
    finish_web_app_init(&mut fresh).unwrap();
    assert_eq!(fresh.tick(), 0);
    assert_eq!(fresh.storage().get("h"), Some(b"1".as_slice()));
    assert_eq!(fresh.storage().get("k15"), Some(&[15u8][..]));
}

#[test]
fn hybrid_unavailable_storage_falls_back_to_ram_while_errors_stay_visible() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("hybrid.test", Ok(false), backing.clone());
    let manifest = test_manifest(false);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing.clone()).unwrap();
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        empty_source(),
        None,
        initial,
        false,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    assert!(app.request_storage(StorageRequest::Save {
        key: "tmp".into(),
        value: b"ram".to_vec(),
    }));
    pump_storage_turn(&mut app, &port).unwrap();
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Written { key: "tmp".into() })
    );
    assert!(
        BrowserStorage::new("hybrid.test", backing.clone())
            .list()
            .unwrap()
            .is_empty()
    );

    let err_probe: Result<bool, StorageError> = Err(StorageError::Io("blocked".into()));
    assert!(hydrate_browser_storage("hybrid.test", &err_probe, backing.clone()).is_err());
    let err_port = MockStoragePort::new("hybrid.test", err_probe, backing.clone());
    assert!(pump_storage_turn(&mut app, &err_port).is_err());

    backing.insert_raw("mp_web:hybrid.test:bad", "zz");
    assert_eq!(
        hydrate_browser_storage("hybrid.test", &Ok(true), backing.clone()).unwrap_err(),
        StorageError::CorruptedOrInvalidated
    );
    backing.insert_raw(
        "mp_web:hybrid.test:bad",
        &"0".repeat(2 * MAX_VALUE_BYTES + 2),
    );
    assert!(matches!(
        hydrate_browser_storage("hybrid.test", &Ok(true), backing),
        Err(StorageError::QuotaExceeded(_))
    ));
}

#[test]
fn non_scripted_manifest_returns_no_plugin_and_rejects_scripted_without_feature() {
    let source = empty_source();
    assert!(
        build_script_plugin(&test_manifest(false), &source, false)
            .unwrap()
            .is_none()
    );
    #[cfg(not(feature = "scripting"))]
    {
        let err = build_script_plugin(&test_manifest(true), &source, false)
            .err()
            .unwrap();
        assert!(err.message().contains("mp_web/scripting"));
    }
}
