//! Allocation guard for 2,000 fixed ticks and registered systems.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_runtime::{FixedStage, GameApp};
use mp_schema::{
    Canvas, Components, EasingName, EntityDef, FlipbookDef, Scene, Transform, TweenDef,
    TweenPropertyName,
};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Both tests in this binary share the global counter; serialize them so
/// parallel test threads cannot pollute each other's measurements.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn move_system(app: &mut GameApp) {
    for transform in app.world_mut().world_mut().query::<&mut Transform>().iter() {
        transform.y += 1.0;
    }
}

#[test]
fn two_thousand_ticks_and_systems_do_not_allocate() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let scene = Scene {
        version: 1,
        name: "allocation-gate".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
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
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    app.run_ticks(2_000);
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(before, after, "fixed tick hot loop allocated on the heap");
}

#[test]
fn auto_wired_fx_does_not_allocate_over_warm_frames() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..120 {
        app.step();
        app.quads_into(&mut quads);
    }
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(before, after, "auto-wired FX allocated on the heap");
}
