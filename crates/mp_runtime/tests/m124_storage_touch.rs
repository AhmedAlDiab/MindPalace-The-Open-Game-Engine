use mp_platform::storage::{StorageError, StorageReply};
use mp_runtime::host_requests::drain_memory_storage;
use mp_runtime::storage::{MAX_STORAGE_KEYS, MemoryStorage};
use mp_runtime::{
    GameApp, GestureConfig, GestureKind, GestureRecognizer, StorageRequest, TouchEvent, TouchPhase,
};
use mp_schema::Scene;

fn app() -> GameApp {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"m124","canvas":{"width":200,"height":200},"root_entities":[]}"#,
    )
    .unwrap();
    GameApp::from_scene(scene, 7).unwrap()
}

fn sample(pointer_id: u32, phase: TouchPhase, timestamp_us: u64) -> TouchEvent {
    TouchEvent {
        pointer_id,
        x: 2.,
        y: 3.,
        phase,
        timestamp_us,
    }
}

fn at(phase: TouchPhase, x: f32, y: f32, timestamp_us: u64) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us,
    }
}

#[test]
fn value_over_limit_is_rejected_and_counted() {
    let mut storage = MemoryStorage::with_limits(4, 8, 64);
    assert!(matches!(
        storage.set("a", &[0u8; 9]),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.rejected_writes(), 1);
    assert_eq!(storage.total_bytes(), 0);
    assert_eq!(storage.len(), 0);
}

#[test]
fn key_cap_rejects_new_keys_but_allows_overwrite() {
    let mut storage = MemoryStorage::with_limits(2, 8, 64);
    storage.set("a", b"aa").unwrap();
    storage.set("b", b"bb").unwrap();
    assert!(matches!(
        storage.set("c", b"cc"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!((storage.len(), storage.total_bytes()), (2, 4));
    // Overwriting at the cap is legal and must not double count bytes.
    storage.set("a", b"aaaa").unwrap();
    assert_eq!((storage.len(), storage.total_bytes()), (2, 6));
    assert_eq!(storage.rejected_writes(), 1);
}

#[test]
fn empty_value_key_can_be_overwritten_at_the_cap() {
    let mut storage = MemoryStorage::with_limits(2, 8, 64);
    // A zero-length value is legal and still occupies a key slot.
    storage.set("a", b"").unwrap();
    assert_eq!((storage.len(), storage.total_bytes()), (1, 0));
    storage.set("b", b"xy").unwrap();
    assert_eq!(storage.len(), 2);
    // An existing empty key at the cap is an overwrite, not a new key.
    storage.set("a", b"1234").unwrap();
    assert_eq!(storage.total_bytes(), 6);
    assert!(matches!(
        storage.set("c", b"z"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.rejected_writes(), 1);
}

#[test]
fn total_byte_cap_is_enforced() {
    let mut storage = MemoryStorage::with_limits(4, 8, 10);
    storage.set("a", b"12345").unwrap();
    assert!(matches!(
        storage.set("b", b"123456"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.total_bytes(), 5);
    storage.remove("a").unwrap();
    assert_eq!(storage.total_bytes(), 0);
    storage.set("a", b"12345").unwrap();
    storage.set("b", b"123").unwrap();
    assert_eq!(storage.total_bytes(), 8);
    storage.clear();
    assert_eq!((storage.total_bytes(), storage.len()), (0, 0));
}

#[test]
fn drain_memory_storage_succeeds_at_key_cap() {
    let mut app = app();
    for index in 0..MAX_STORAGE_KEYS {
        let key = format!("k{index}");
        app.storage_mut().set(&key, b"v").unwrap();
    }
    assert_eq!(app.storage().len(), MAX_STORAGE_KEYS);
    // A brand-new key cannot land at the cap; the quota error is an `Io`.
    assert!(matches!(
        app.storage_mut().set("brand-new", b"v"),
        Err(StorageError::QuotaExceeded(_))
    ));
    // `drain_memory_storage` re-writes a key it just read, so an overwrite at
    // the cap must still succeed end to end.
    assert!(app.request_storage(StorageRequest::Save {
        key: "k0".into(),
        value: vec![7, 7],
    }));
    drain_memory_storage(&mut app);
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Written { key: "k0".into() })
    );
    assert_eq!(app.storage().len(), MAX_STORAGE_KEYS);
    assert_eq!(app.storage().get("k0"), Some(&[7u8, 7][..]));
}

#[test]
fn hitstop_overflow_keeps_terminal_up_and_reports_drops() {
    let mut app = app();
    app.hitstop(200);
    for index in 0..100 {
        app.push_touch_event(sample(0, TouchPhase::Move, index));
    }
    app.push_touch_event(sample(0, TouchPhase::Up, 100));
    app.step();
    // Frozen tick: the live samples are visible, then copied into the 64-slot
    // buffer, which drops the oldest 101 - 64 = 37.
    assert_eq!(app.touch_events().len(), 101);
    assert_eq!(app.dropped_buffered_touches(), 37);
    app.set_time_scale(1.0);
    let remaining = app.time_control().hitstop_remaining();
    app.run_ticks(u64::from(remaining));
    app.step();
    let events = app.touch_events();
    assert_eq!(events.len(), 64);
    assert_eq!(events.first().map(|event| event.timestamp_us), Some(37));
    let last = events.last().unwrap();
    assert_eq!(
        (last.phase, last.pointer_id, last.timestamp_us),
        (TouchPhase::Up, 0, 100)
    );
}

#[test]
fn duplicate_down_and_cancel_samples_arrive_in_order() {
    let mut app = app();
    app.hitstop(1);
    app.push_touch_event(sample(0, TouchPhase::Down, 1));
    app.push_touch_event(sample(0, TouchPhase::Move, 2));
    app.push_touch_event(sample(0, TouchPhase::Cancel, 3));
    app.push_touch_event(sample(0, TouchPhase::Down, 4));
    app.push_touch_event(sample(0, TouchPhase::Down, 5));
    app.step(); // frozen: every sample is deferred
    app.step(); // moving: drained in FIFO order
    let phases: Vec<_> = app.touch_events().iter().map(|e| e.phase).collect();
    assert_eq!(
        phases,
        vec![
            TouchPhase::Down,
            TouchPhase::Move,
            TouchPhase::Cancel,
            TouchPhase::Down,
            TouchPhase::Down,
        ]
    );
    // The buffer is pointer-id agnostic; the recognizer must not panic on the
    // duplicate `Down` and emits no gesture for these samples.
    assert!(app.gesture_events().is_empty());
}

#[test]
fn clear_buffered_touches_discards_pending_and_gestures() {
    // `clear_buffered_touches` must call `gestures.clear()`: without it the drag
    // survives the clear and the post-clear `Up` emits a `DragEnd`/`Swipe` on
    // the next moving tick. The recognizer also leaves exactly one cancelled
    // `DragEnd` behind on clear, and a repeated clear is silent.
    let (down, far) = (
        at(TouchPhase::Down, 10., 10., 1),
        at(TouchPhase::Move, 200., 200., 2),
    );
    let mut recognizer = GestureRecognizer::new(GestureConfig::default());
    recognizer.process(1, &[down]);
    recognizer.process(2, &[far]);
    assert!(!recognizer.events().is_empty(), "drag must be active");
    recognizer.clear();
    assert_eq!(recognizer.events().len(), 1);
    assert!(matches!(
        recognizer.events()[0].kind,
        GestureKind::DragEnd { cancelled: true }
    ));
    recognizer.clear();
    assert!(
        recognizer.events().is_empty(),
        "second clear must be silent"
    );
    assert_eq!(recognizer.dropped(), 0, "clear must not count drops");
    // App side: the drag is aborted at clear, so exactly one cancelled
    // `DragEnd` is visible right after, and the later `Up` is only a sample.
    let mut app = app();
    app.push_touch_event(down);
    app.step();
    app.push_touch_event(far);
    app.step();
    assert!(!app.gesture_events().is_empty(), "app drag must be active");
    app.hitstop(1);
    app.push_touch_event(at(TouchPhase::Move, 3., 4., 3));
    app.step();
    app.clear_buffered_touches();
    let cleared = app.gesture_events();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0].end, [200., 200.]);
    assert!(matches!(
        cleared[0].kind,
        GestureKind::DragEnd { cancelled: true }
    ));
    app.push_touch_event(at(TouchPhase::Up, 5., 6., 5));
    app.set_time_scale(1.0);
    app.step();
    let events = app.touch_events();
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].timestamp_us, events[0].phase),
        (5, TouchPhase::Up)
    );
    // No second `DragEnd` and no `Swipe`: the drag already ended at clear.
    assert!(app.gesture_events().is_empty());
    assert_eq!(app.dropped_buffered_touches(), 0);
}
