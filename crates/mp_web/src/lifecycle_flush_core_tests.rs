//! Host tests for `LifecycleFlushCore` cycles, borrow contention, errors, and RAM fallback.

use std::cell::RefCell;

use mp_platform::PlatformEvent;
use mp_platform::storage::browser::BrowserStorage;
use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
use mp_runtime::StorageRequest;
use mp_runtime::host_requests::MAX_STORAGE_REPLIES;

use super::*;
use crate::host_loop::test_support::{
    MockBrowserBacking, MockStoragePort, empty_source, test_manifest, test_scene,
};
use crate::host_loop::{build_web_app, finish_web_app_init};
use crate::host_storage::hydrate_browser_storage;

fn make_app(port: &MockStoragePort, persistent: bool) -> RefCell<GameApp> {
    let manifest = test_manifest(false);
    let initial =
        hydrate_browser_storage(&port.namespace, &port.probe, port.backing.clone()).unwrap();
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        empty_source(),
        None,
        initial,
        persistent,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    RefCell::new(app)
}

#[test]
fn repeated_hidden_visible_cycles_flush_only_when_hidden_or_queued() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("cycle.test", Ok(true), backing.clone());
    let app = make_app(&port, true);
    let core = LifecycleFlushCore::new();

    // Clean visible + clean drain perform zero flushes.
    core.handle_event(
        LifecycleEventKind::VisibilityChange { hidden: false },
        &app,
        &port,
    );
    assert!(!core.drain_deferred(&mut app.borrow_mut(), &port));
    assert_eq!(backing.flush_count(), 0);

    // hidden -> visible -> hidden cycle flushes on each hidden event only.
    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "step".into(),
        value: b"1".to_vec(),
    }));
    core.handle_event(
        LifecycleEventKind::VisibilityChange { hidden: true },
        &app,
        &port,
    );
    assert_eq!(backing.flush_count(), 1);
    assert_eq!(
        BrowserStorage::new("cycle.test", backing.clone())
            .read("step")
            .unwrap(),
        b"1"
    );

    core.handle_event(
        LifecycleEventKind::VisibilityChange { hidden: false },
        &app,
        &port,
    );
    assert_eq!(backing.flush_count(), 1);

    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "step".into(),
        value: b"2".to_vec(),
    }));
    core.handle_event(
        LifecycleEventKind::VisibilityChange { hidden: true },
        &app,
        &port,
    );
    assert_eq!(backing.flush_count(), 2);
    assert_eq!(
        BrowserStorage::new("cycle.test", backing)
            .read("step")
            .unwrap(),
        b"2"
    );
    assert!(!core.drain_deferred(&mut app.borrow_mut(), &port));
}

#[test]
fn borrow_contention_defers_and_promotes_severity_without_dropping_writes() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("defer.test", Ok(true), backing.clone());
    let app = make_app(&port, true);
    let core = LifecycleFlushCore::new();

    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "pending".into(),
        value: b"ok".to_vec(),
    }));

    // Hold a shared borrow (mirroring hybrid.rs awaiting render_frame).
    {
        let _read_guard = app.borrow();
        core.handle_event(
            LifecycleEventKind::VisibilityChange { hidden: true },
            &app,
            &port,
        );
        assert_eq!(core.pending(), PendingFlush::Hidden);
        // Returning visible must not drop an already-queued flush.
        core.handle_event(
            LifecycleEventKind::VisibilityChange { hidden: false },
            &app,
            &port,
        );
        assert_eq!(core.pending(), PendingFlush::Hidden);
        // Unload promotes Hidden -> Unload and persisted pagehide never downgrades it.
        core.handle_event(
            LifecycleEventKind::PageHide { persisted: false },
            &app,
            &port,
        );
        assert_eq!(core.pending(), PendingFlush::Unload);
        core.handle_event(
            LifecycleEventKind::PageHide { persisted: true },
            &app,
            &port,
        );
        assert_eq!(core.pending(), PendingFlush::Unload);
        assert_eq!(backing.flush_count(), 0);
    }

    assert!(core.drain_deferred(&mut app.borrow_mut(), &port));
    assert_eq!(core.pending(), PendingFlush::None);
    assert_eq!(backing.flush_count(), 1);
    assert_eq!(
        BrowserStorage::new("defer.test", backing.clone())
            .read("pending")
            .unwrap(),
        b"ok"
    );
    // Second drain is a no-op with zero redundant flushes.
    assert!(!core.drain_deferred(&mut app.borrow_mut(), &port));
    assert_eq!(backing.flush_count(), 1);

    // Hold an exclusive borrow (mirroring host.rs awaiting render_frame).
    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "mut_pending".into(),
        value: b"ok2".to_vec(),
    }));
    {
        let _write_guard = app.borrow_mut();
        core.handle_event(LifecycleEventKind::BeforeUnload, &app, &port);
        assert_eq!(core.pending(), PendingFlush::Unload);
    }
    assert!(core.drain_deferred(&mut app.borrow_mut(), &port));
    assert_eq!(backing.flush_count(), 2);
    assert_eq!(
        BrowserStorage::new("defer.test", backing)
            .read("mut_pending")
            .unwrap(),
        b"ok2"
    );
}

struct FailingStoragePort {
    probe: Result<bool, StorageError>,
}

impl WebStoragePort for FailingStoragePort {
    fn storage_probe(&self) -> Result<bool, StorageError> {
        self.probe.clone()
    }

    fn pending_storage_events(&self) -> usize {
        0
    }

    fn dispatch_storage_request(&self, _request: StorageRequest) {}

    fn take_storage_events(&self, _limit: usize) -> [Option<PlatformEvent>; MAX_STORAGE_REPLIES] {
        std::array::from_fn(|_| None)
    }

    fn sync_flush_storage(&self) -> Result<(), StorageError> {
        Err(StorageError::QuotaExceeded("full".into()))
    }
}

#[test]
fn storage_flush_errors_do_not_panic_or_corrupt_refcell_state() {
    let manifest = test_manifest(false);
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        empty_source(),
        None,
        mp_runtime::MemoryStorage::new(),
        true,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    let app = RefCell::new(app);
    let core = LifecycleFlushCore::new();

    let io_err_port = FailingStoragePort {
        probe: Err(StorageError::Io("storage denied".into())),
    };
    core.handle_event(
        LifecycleEventKind::PageHide { persisted: false },
        &app,
        &io_err_port,
    );
    assert!(app.try_borrow_mut().is_ok());

    let quota_port = FailingStoragePort { probe: Ok(true) };
    {
        let _guard = app.borrow();
        core.handle_event(
            LifecycleEventKind::VisibilityChange { hidden: true },
            &app,
            &quota_port,
        );
    }
    assert!(core.drain_deferred(&mut app.borrow_mut(), &quota_port));
    assert_eq!(core.pending(), PendingFlush::None);
    assert!(app.try_borrow_mut().is_ok());
}

#[test]
fn unavailable_storage_hybrid_lifecycle_flush_drains_ram_cleanly() {
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("ram.test", Ok(false), backing.clone());
    let app = make_app(&port, false);
    let core = LifecycleFlushCore::new();

    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "ram_key".into(),
        value: b"mem".to_vec(),
    }));
    core.handle_event(
        LifecycleEventKind::VisibilityChange { hidden: true },
        &app,
        &port,
    );
    assert_eq!(
        app.borrow_mut().take_storage_reply(),
        Some(StorageReply::Written {
            key: "ram_key".into()
        })
    );
    assert_eq!(backing.flush_count(), 0);

    assert!(app.borrow_mut().request_storage(StorageRequest::Save {
        key: "ram_unload".into(),
        value: b"mem2".to_vec(),
    }));
    {
        let _read_guard = app.borrow();
        core.handle_event(
            LifecycleEventKind::PageHide { persisted: false },
            &app,
            &port,
        );
        assert_eq!(core.pending(), PendingFlush::Unload);
    }
    assert!(core.drain_deferred(&mut app.borrow_mut(), &port));
    assert_eq!(
        app.borrow_mut().take_storage_reply(),
        Some(StorageReply::Written {
            key: "ram_unload".into()
        })
    );
    assert_eq!(backing.flush_count(), 0);
}
