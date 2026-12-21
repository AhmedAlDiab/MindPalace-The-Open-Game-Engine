//! 13th release allocation guard: 0 Rust heap allocations + bounded Luau VM memory.

use std::alloc::{GlobalAlloc, Layout, System};

use mp_runtime::GameApp;
use mp_schema::{Canvas, Components, EntityDef, Scene, Transform};
use mp_script::{ScriptConfig, ScriptPlugin};

thread_local! {
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn counting() -> bool {
    COUNTING.try_with(std::cell::Cell::get).unwrap_or(false)
}

fn begin() -> usize {
    COUNTING.with(|flag| flag.set(true));
    ALLOCATIONS.with(std::cell::Cell::get)
}

fn end() -> usize {
    COUNTING.with(|flag| flag.set(false));
    ALLOCATIONS.with(std::cell::Cell::get)
}

struct CountingAllocator;

// SAFETY: delegates directly to `System` with unchanged layouts and pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            ALLOCATIONS.with(|c| c.set(c.get() + 1));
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
            ALLOCATIONS.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "script-alloc-gate".to_owned(),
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
            name: Some("player".to_owned()),
            components: Components {
                transform: Some(Transform::default()),
                ..Components::default()
            },
        }],
    }
}

const HOT_SCRIPT: &str = r#"--!strict
local M = {}

function M.on_init(state)
    state.ticks = 0
    state.acc = 0.0
    state.player = mp.entity("player")
end

function M.on_tick(state, dt)
    state.ticks += 1
    state.acc += mp.rng() * 0.01 + dt
    local id = state.player
    if id then
        local x, y = mp.pos(id)
        local angle = state.ticks * 0.05
        mp.set_pos(id, x + mp.cos(angle) * 0.5, y + mp.sin(angle) * 0.5)
    end
end

return M
"#;

#[test]
fn six_hundred_script_ticks_do_not_allocate_rust_heap_and_bound_lua_memory() {
    let plugin = ScriptPlugin::from_source("hot.luau", HOT_SCRIPT, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");

    // Warm up VM, `on_init`, bridge calls, and Lua incremental GC.
    app.run_ticks(60);
    let mem_before = app.runtime_hook_used_memory();

    let allocs_before = begin();
    app.run_ticks(600);
    let allocs_after = end();

    let mem_after = app.runtime_hook_used_memory();
    assert_eq!(
        allocs_before,
        allocs_after,
        "scripted tick hot loop performed {} Rust heap allocation(s)",
        allocs_after - allocs_before
    );
    assert!(
        mem_after <= 1024 * 1024,
        "Luau VM memory exceeded 1 MiB bound: {mem_after} B"
    );
    assert!(
        mem_after.saturating_sub(mem_before) <= 8 * 1024,
        "Luau VM memory grew unexpectedly over 600 ticks: before={mem_before} B, after={mem_after} B"
    );
    eprintln!(
        "mp_script zero_allocation: rust_allocs=0, lua_mem_before={mem_before}B, lua_mem_after={mem_after}B, delta={}B",
        mem_after as isize - mem_before as isize
    );
}
