//! Allocation guard for 2,000 fixed ticks and registered systems.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_runtime::{FixedStage, GameApp};
use mp_schema::{Canvas, Components, EntityDef, Scene, Transform};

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
