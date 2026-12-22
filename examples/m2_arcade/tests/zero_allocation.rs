//! Zero-allocation guard for 600+ Star Sweeper fixed ticks and quad emission.
#![cfg(not(target_os = "android"))]

#[path = "../src/audio.rs"]
mod audio;
#[path = "../src/components.rs"]
mod components;
#[path = "../src/plugin.rs"]
mod plugin;
#[path = "../src/systems.rs"]
mod systems;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;

use mp_audio::AudioHandle;
use mp_platform::FsAssetSource;
use mp_render_2d::QuadInstance;
use mp_runtime::{GameApp, GamePlugin, InputScript};
use mp_schema::validate_scene;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
}

struct CountingAllocator;

// SAFETY: every operation delegates to `System` with the caller's original
// layout and pointer; the counter is local to the calling thread.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        // SAFETY: caller upholds `GlobalAlloc::alloc`'s non-zero size/alignment contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` and `layout` come directly from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        // SAFETY: caller upholds `GlobalAlloc::realloc` invariants for `ptr`/`layout`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn star_sweeper_steady_state_ticks_and_quads_do_not_allocate() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scene_path = manifest_dir.join("scenes/game.scene.json");
    let scene_text = std::fs::read_to_string(&scene_path).unwrap();
    let scene = validate_scene(&scene_path.display().to_string(), &scene_text).unwrap();
    let script: InputScript = serde_json::from_str(include_str!("../test-input.json")).unwrap();

    let plugin = plugin::StarSweeper;
    let bank = plugin.audio_bank().unwrap();
    let source = Arc::new(FsAssetSource::new(""));
    let mut app =
        GameApp::from_scene_with_source_and_plugin(scene, 42, source, scene_path, &plugin).unwrap();
    app.set_audio(AudioHandle::null(bank));
    app.set_input_script(script);

    let mut quads: Vec<QuadInstance> = Vec::with_capacity(4096);
    // Warm pool creation, first HUD write, and quad buffer before counting.
    app.run_ticks(2);
    app.quads_into(&mut quads);

    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    for _ in 0..600 {
        app.step();
        app.quads_into(&mut quads);
    }
    let after = ALLOCATIONS.get();
    assert_eq!(
        after, before,
        "Star Sweeper fixed ticks or quad emission allocated on the heap"
    );
    assert!(!quads.is_empty());
}
