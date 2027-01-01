//! Allocation guard for 2,000 fixed ticks and registered systems.

use std::alloc::{GlobalAlloc, Layout, System};

use mp_runtime::{FixedStage, GameApp};
use mp_schema::{
    Canvas, Components, EasingName, EntityDef, FlipbookDef, Scene, Transform, TweenDef,
    TweenPropertyName,
};

thread_local! {static ALLOCATIONS:std::cell::Cell<usize> = const {std::cell::Cell::new(0)};}

thread_local! {
    /// Set only by the thread that is measuring, so allocations from the
    /// libtest output thread can never enter a measurement window.
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread is inside a measurement window.
fn counting() -> bool {
    COUNTING.try_with(|flag| flag.get()).unwrap_or(false)
}

struct CountGuard;

impl Drop for CountGuard {
    fn drop(&mut self) {
        let _ = COUNTING.try_with(|flag| flag.set(false));
    }
}

fn begin() -> (CountGuard, usize) {
    let _ = COUNTING.try_with(|flag| flag.set(true));
    (
        CountGuard,
        ALLOCATIONS.try_with(std::cell::Cell::get).unwrap_or(0),
    )
}

fn end(guard: CountGuard) -> usize {
    drop(guard);
    ALLOCATIONS.try_with(std::cell::Cell::get).unwrap_or(0)
}

struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
        }
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counting() {
            let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
        }
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn move_system(app: &mut GameApp) {
    for transform in app.world_mut().world_mut().query::<&mut Transform>().iter() {
        transform.y += 1.0;
    }
}

#[test]
fn two_thousand_ticks_and_systems_do_not_allocate() {
    let scene = Scene {
        version: 1,
        name: "allocation-gate".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: None,
            components: Components {
                transform: Some(Transform::default()),
                ..Components::default()
            },
        }],
    };
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.add_fixed_system(FixedStage::Update, move_system);
    app.step(); // warm lazy/library paths before measuring
    let (guard, before) = begin();
    app.run_ticks(2_000);
    let after = end(guard);
    assert_eq!(before, after, "fixed tick hot loop allocated on the heap");
}

#[test]
fn camera_hierarchy_time_and_pool_stay_allocation_free_together() {
    use mp_runtime::prelude::*;
    let scene = serde_json::from_str(r#"{"name":"m11-gate","canvas":{"width":128,"height":128},"root_entities":[{"id":1,"components":{"Transform":{}}},{"id":2,"components":{"Transform":{"x":2},"Parent":{"entity":1},"ShapeSdf":{"shape":"circle","size":[4,4]}}}]}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.add_fixed_system(FixedStage::Update, move_system);
    app.camera_rig_mut()
        .set_follow(Some(CameraFollow::Entity(StableId(2))));
    let mut pool = EntityPool::<8>::new();
    for id in 1..=8 {
        assert!(pool.register(StableId(id)));
    }
    let mut quads = Vec::with_capacity(512);
    app.step();
    app.quads_into(&mut quads);
    let (guard, before) = begin();
    for tick in 0..2000 {
        if tick % 17 == 0 {
            app.hitstop(2);
            app.camera_rig_mut().add_trauma(0.4);
        }
        app.set_time_scale(if tick % 2 == 0 { 0.5 } else { 1. });
        app.push_touch_event(mp_runtime::TouchEvent {
            pointer_id: 0,
            x: 0.,
            y: 0.,
            phase: TouchPhase::Down,
            timestamp_us: tick,
        });
        if let Some(id) = pool.acquire() {
            pool.release(id);
        }
        for id in pool.iter_active() {
            std::hint::black_box(id);
        }
        app.step();
        app.quads_into(&mut quads);
        std::hint::black_box(app.world_transform(StableId(2)));
        assert!(app.request_haptic(HapticKind::Light));
        assert_eq!(app.take_haptics().count(), 1);
        std::hint::black_box(app.dropped_gesture_count());
    }
    let after = end(guard);
    assert_eq!(before, after, "M11 hot paths allocated");
}

#[test]
fn auto_wired_fx_does_not_allocate_over_warm_frames() {
    // Active tween + emitter(burst+rate) + transition + flipbook defs: the
    // pools are built at load (cold), stepped and emitted per tick (hot).
    let scene = Scene {
        version: 1,
        name: "fx-gate".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: vec![TweenDef {
            entity: 1,
            property: TweenPropertyName::Position,
            from: [0.0, 0.0, 0.0, 0.0],
            to: [120.0, 60.0, 0.0, 0.0],
            seconds: 2.0,
            easing: EasingName::Linear,
        }],
        transitions: vec![mp_schema::TransitionDef {
            kind: mp_schema::TransitionKindName::Fade,
            out_seconds: 1.0,
            in_seconds: 1.0,
        }],
        particle_emitters: vec![mp_schema::EmitterDef {
            entity: 1,
            lifetime: 1.0,
            speed: [40.0, 120.0],
            gravity: [0.0, 120.0],
            start_size: 24.0,
            end_size: 0.0,
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 0.0],
            rate: 30.0,
            burst: 12,
        }],
        flipbooks: vec![FlipbookDef {
            entity: 1,
            atlas: "missing.atlas.json".into(),
            frames: vec!["a".into()],
            fps: 12.0,
            looping: true,
            z_layer: 1.0,
        }],
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: None,
            components: Components {
                transform: Some(Transform::default()),
                ..Components::default()
            },
        }],
    };
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let mut quads = Vec::new();
    app.quads_into(&mut quads);
    app.run_ticks(30); // warm: burst, tween apply, flipbook lookup misses
    // Warm the output vec capacity too (hosts reserve once outside the loop).
    app.quads_into(&mut quads);
    for _ in 0..4 {
        app.step();
        app.quads_into(&mut quads);
    }
    app.reserve_quad_capacity(&mut quads, 512);
    let (guard, before) = begin();
    for _ in 0..120 {
        app.step();
        app.quads_into(&mut quads);
    }
    let after = end(guard);
    assert_eq!(before, after, "auto-wired FX allocated on the heap");
}

#[test]
fn gestures_do_not_allocate_over_warm_ticks() {
    use mp_runtime::TouchPhase::{Cancel, Down, Move, Up};
    use mp_runtime::{GestureConfig, GestureRecognizer, TouchEvent};
    let mut recognizer = GestureRecognizer::new(GestureConfig::default());
    let touch = |pointer_id, phase, x, timestamp_us| TouchEvent {
        pointer_id,
        x,
        y: 0.,
        phase,
        timestamp_us,
    };
    let down = touch(0, Down, 0., 0);
    let drag = touch(0, Move, 20., 1);
    let motion = touch(0, Move, 50., 2);
    let up = touch(0, Up, 64., 2);
    let cancel = touch(0, Cancel, 64., 2);
    let second = touch(1, Down, 120., 1);
    let opposing = touch(1, Move, 60., 2);
    let lift = touch(1, Up, 60., 2);
    let samples: &[&[TouchEvent]] = &[
        &[down, drag, up],
        &[down, drag, second, motion, up, opposing, lift],
        &[down, drag, second, opposing, lift, motion, up],
        &[down, second, drag, opposing, up, lift],
        &[down, drag, second, motion, cancel, lift],
    ];
    let mut multi = GestureRecognizer::new(GestureConfig {
        multi_touch: true,
        ..GestureConfig::default()
    });
    let multi_samples: &[&[TouchEvent]] = &[
        &[down, second, opposing, lift, up],
        &[down, second, up, touch(1, Up, 120., 2)],
    ];
    for sample in samples {
        recognizer.process(1, sample);
    }
    for sample in multi_samples {
        multi.process(1, sample);
    }
    let (guard, before) = begin();
    for tick in 2..2000 {
        for sample in samples {
            recognizer.process(tick, sample);
            std::hint::black_box(recognizer.events());
        }
        for sample in multi_samples {
            multi.process(tick, sample);
            std::hint::black_box(multi.events());
        }
    }
    let after = end(guard);
    assert_eq!(before, after, "gesture recognizer allocated");
}

#[test]
fn strokes_do_not_allocate_over_warm_ticks() {
    use mp_runtime::stroke::StrokeBuffer;
    use mp_runtime::{StrokeConfig, SweepShape, SweepTarget, TouchEvent, TouchPhase};
    let mut buffer = StrokeBuffer::new(StrokeConfig::default());
    assert_eq!(
        buffer.set_sweep_targets(&[
            SweepTarget {
                id: 1,
                shape: SweepShape::Circle {
                    center: [20.0, 0.0],
                    radius: 6.0,
                },
            },
            SweepTarget {
                id: 2,
                shape: SweepShape::Aabb {
                    min: [40.0, -8.0],
                    max: [56.0, 8.0],
                },
            },
        ]),
        2
    );
    let down = TouchEvent {
        pointer_id: 0,
        x: 0.,
        y: 0.,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    };
    let mid = TouchEvent {
        pointer_id: 0,
        x: 20.,
        y: 0.,
        phase: TouchPhase::Move,
        timestamp_us: 1,
    };
    let up = TouchEvent {
        pointer_id: 0,
        x: 64.,
        y: 0.,
        phase: TouchPhase::Up,
        timestamp_us: 2,
    };
    buffer.process(&[down, mid, up]);
    let (guard, before) = begin();
    for _ in 0..2000 {
        buffer.process(&[down, mid, up]);
        std::hint::black_box(buffer.events());
        std::hint::black_box(buffer.path(0));
    }
    let after = end(guard);
    assert_eq!(before, after, "stroke buffer allocated");
}

#[test]
fn warmed_storage_flush_snapshots_preserve_fifo_and_origins_without_allocating() {
    use mp_platform::storage::StorageReply;
    use mp_runtime::StorageRequest;
    use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS};

    let scene =
        serde_json::from_str(r#"{"name":"flush","canvas":{"width":320,"height":240}}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let mut run = |count| {
        for _ in 0..count {
            for index in 0..MAX_STORAGE_REQUESTS {
                if index % 4 == 0 || index % 4 == 3 {
                    assert!(app.request_storage(StorageRequest::Flush));
                } else {
                    assert!(app.request_script_storage_flush());
                }
            }
            for pair in 0..MAX_STORAGE_REQUESTS / 2 {
                let requests = app.take_storage_request_batch(2);
                assert_eq!(
                    requests[..2],
                    [Some(StorageRequest::Flush), Some(StorageRequest::Flush)]
                );
                assert!(requests[2..].iter().all(Option::is_none));
                app.apply_storage_reply(StorageReply::Flushed);
                let host_first = pair % 2 == 0;
                assert_eq!(
                    app.take_script_storage_reply(),
                    if host_first {
                        None
                    } else {
                        Some(StorageReply::Flushed)
                    }
                );
                let replies = app.take_storage_reply_batch();
                app.apply_storage_reply(StorageReply::Flushed);
                assert_eq!(
                    replies[0],
                    if host_first {
                        Some(StorageReply::Flushed)
                    } else {
                        None
                    }
                );
                assert!(replies[1..].iter().all(Option::is_none));
                assert_eq!(
                    app.take_script_storage_reply(),
                    if host_first {
                        Some(StorageReply::Flushed)
                    } else {
                        None
                    }
                );
                assert_eq!(
                    app.take_storage_reply(),
                    if host_first {
                        None
                    } else {
                        Some(StorageReply::Flushed)
                    }
                );
                assert_eq!(app.storage_reply_slots_remaining(), MAX_STORAGE_REPLIES);
            }
            assert!(
                app.take_storage_request_batch(MAX_STORAGE_REQUESTS)
                    .iter()
                    .all(Option::is_none)
            );
        }
    };
    run(60);
    let (guard, before) = begin();
    run(600);
    let after = end(guard);
    assert_eq!(before, after, "storage flush snapshots allocated");
    assert_eq!(app.dropped_storage_count(), 0);
    assert_eq!(app.dropped_storage_reply_count(), 0);
    assert_eq!(app.tick(), 0);
}
