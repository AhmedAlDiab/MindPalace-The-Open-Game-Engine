//! Independent hot-path guard for successful scoped Luau verbs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mp_core::StableId;
use mp_runtime::{GameApp, UiTree};
use mp_schema::{ShapeSdf, SpriteRenderer, Tilemap, Transform};
use mp_script::{ScriptConfig, ScriptError, ScriptVm, with_app_scope};

static REQUESTED: AtomicUsize = AtomicUsize::new(0);
static COUNTING: AtomicBool = AtomicBool::new(false);

fn record(bytes: usize) {
    if COUNTING.load(Ordering::SeqCst) {
        REQUESTED.fetch_add(bytes, Ordering::Relaxed);
    }
}

struct CountingAllocator;

// SAFETY: forward the original pointers and layouts to the system allocator.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        // SAFETY: layout is supplied by the caller unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the matching allocation also used System.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        // SAFETY: pointer, original layout and new size are unchanged.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

struct Assets;

impl mp_platform::AssetSource for Assets {
    fn read_bytes(&self, _: &std::path::Path) -> std::io::Result<Vec<u8>> {
        Ok(br#"{"image":"a.rgba","width":8,"height":4,"frames":{
            "a":{"x":0,"y":0,"w":4,"h":4},
            "longer-frame-name":{"x":4,"y":0,"w":4,"h":4}
        }}"#
        .to_vec())
    }
}

const HOT_VERBS: &str = r#"--!strict
return { step = function(on)
    assert(mp.storage_get('slot') == 'ready')
    assert(mp.set_frame(1, 'longer-frame-name') == true)
    assert(mp.set_frame(1, 'a') == true)
    assert(mp.set_tint(1, 0.25, 0, 1, 1) == true)
    assert(mp.set_tint(2, 1, 0, 0, 0.5) == true)
    assert(mp.tween_pos(1, 10, 20, 1) == true)
    assert(mp.tween_pos(1, 20, 10, 2) == true)
    assert(mp.stop_tween(1) == true)
    assert(mp.tween_pos(2, 8, 9, 0) == true)
    assert(mp.ui_text('score', on and '12' or '界') == true)
    assert(mp.ui_text('tag', on and 'ready' or 'wait') == true)
    assert(mp.ui_visible('tag', on) == true)
    assert(mp.ui_slider('hp', on and 0.75 or 0.25) == true)
    assert(mp.ui_slider('gain', on and 1 or 0) == true)
    assert(mp.ui_toggle('sound', on) == true)
    assert(mp.ui_disabled('play', on) == true)
    assert(mp.ui_color('icon', 1, 0, 0.5, on and 1 or 0.25) == true)
    assert(mp.camera_set_position(64, 64) == true)
    assert(mp.camera_follow(1) == true)
    assert(mp.camera_set_zoom(on and 1.5 or 1) == true)
    assert(mp.camera_shake(0.1) == true)
    local tile = on and 87 or 32
    assert(mp.tile_set(3, 0, 0, tile) == true)
    assert(mp.tile_get(3, 0, 0) == tile)
end }
"#;

fn measure(vm: &ScriptVm, run: impl FnOnce() -> Result<(), ScriptError>) {
    let before = vm.used_memory();
    REQUESTED.store(0, Ordering::SeqCst);
    COUNTING.store(true, Ordering::SeqCst);
    let result = run();
    COUNTING.store(false, Ordering::SeqCst);
    let rust_bytes = REQUESTED.load(Ordering::SeqCst);
    let after = vm.used_memory();
    assert_ne!(rust_bytes, usize::MAX, "allocation counter saturated");
    result.expect("all measured callbacks must succeed");
    assert_eq!(rust_bytes, 0, "Rust bytes requested");
    assert_eq!(after, before, "Luau heap changed");
    assert!(after <= 1024 * 1024);
}

fn check_hud(tree: &UiTree, on: bool) {
    let widgets = tree.widgets();
    let slot = |name| widgets.slot(tree.widget_by_name(name).unwrap()).unwrap();
    let score = tree.node_by_name("score").unwrap();
    assert_eq!(
        widgets.text_for_node(score),
        Some(if on { "12" } else { "界" })
    );
    let tag = slot("tag");
    assert_eq!(tag.label.as_str(), if on { "ready" } else { "wait" });
    assert_eq!(tree.node_hidden(tag.node), !on);
    assert_eq!(slot("hp").slider.value, if on { 0.75 } else { 0.25 });
    assert_eq!(slot("gain").slider.value, if on { 1. } else { 0. });
    assert_eq!(slot("sound").toggle.on, on);
    assert_eq!(slot("play").disabled, on);
    let icon = &slot("icon").image;
    assert!(icon.resolved);
    assert_eq!(icon.tint, [1., 0., 0.5, if on { 1. } else { 0.25 }]);
}

fn check_world(app: &GameApp, on: bool) {
    let view = app.camera_rig().unshaken_view([128., 128.]);
    assert_eq!([view.x, view.y], [0., 0.]);
    assert_eq!(view.zoom, if on { 1.5 } else { 1. });
    assert!(app.camera_rig().trauma() > 0.);
    let tilemap = app.world().get::<&Tilemap>(StableId(3)).unwrap();
    assert_eq!(tilemap.rows[0], if on { "W" } else { " " });
    assert_eq!(app.tilemap_is_solid(StableId(3), [0.5, 0.5]), on);
}

#[test]
fn warmed_successful_verbs_request_zero_rust_bytes() {
    let scene = serde_json::from_str(
        r#"{"name":"verbs","canvas":{"width":128,"height":128},"root_entities":[
            {"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"a.json","frame":"a"}}},
            {"id":2,"components":{"Transform":{},"ShapeSdf":{"shape":"circle","size":[8,8]}}},
            {"id":3,"components":{"Transform":{},"Tilemap":{"tile_size":[1,1],"legend":{"W":{"solid":true,"color":[1,1,1,1]}},"rows":[" "]}}}
        ],"ui":{"root":{"type":"stack","children":[
            {"type":"text","name":"score","text":"0"},
            {"type":"progress_bar","name":"hp"},
            {"type":"slider","name":"gain"},
            {"type":"toggle","name":"sound","label":"Sound"},
            {"type":"button","name":"play","label":"Play"},
            {"type":"image","name":"icon","atlas":"a.json","sprite":"a"}
        ]}}}"#,
    )
    .unwrap();
    let mut app =
        GameApp::from_scene_with_source(scene, 42, Arc::new(Assets), "main.json").unwrap();
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let module = vm.load_module("verbs.luau", HOT_VERBS).unwrap();
    let step: mlua::Function = module.get("step").unwrap();
    // Storage writes, badge creation and initial layout are cold operations.
    app.storage_mut().set("script.slot", b"ready").unwrap();
    app.ui_create_badge("tag", "initial").unwrap();
    let mut ui = None;
    let mut run = |app: &mut GameApp, count| -> Result<(), ScriptError> {
        for _ in 0..count {
            let on = app.tick().is_multiple_of(2);
            with_app_scope(app, || vm.call::<_, ()>(&step, on, "verbs.luau"))?;
            app.step();
            assert_eq!(app.ui_mutations().len(), 8);
            app.present_headless_ui(&mut ui);
            assert!(app.ui_mutations().is_empty());
            check_hud(ui.as_ref().unwrap(), on);
            check_world(app, on);
        }
        Ok(())
    };
    // Includes cold frame string growth, VM setup and initial ECS queries.
    run(&mut app, 60).unwrap();
    measure(&vm, || run(&mut app, 600));
    assert_eq!(app.dropped_tweens(), 0);
    assert_eq!(app.tweens_mut().active(), 0);
    assert_eq!(app.tick(), 660);
    {
        let sprite = app.world().get::<&SpriteRenderer>(StableId(1)).unwrap();
        assert_eq!(sprite.frame, "a");
        assert_eq!(sprite.color, [0.25, 0., 1., 1.]);
        let shape = app.world().get::<&ShapeSdf>(StableId(2)).unwrap();
        assert_eq!(shape.fill, [1., 0., 0., 0.5]);
        assert_eq!(shape.border, shape.fill);
        let tr = app.world().get::<&Transform>(StableId(2)).unwrap();
        assert_eq!([tr.x, tr.y], [8., 9.]);
    }
}

#[test]
fn warmed_audio_requests_use_zero_rust_and_lua_bytes() {
    use mp_audio::{AudioHandle, ClipBank, ClipId};

    let scene =
        serde_json::from_str(r#"{"name":"audio","canvas":{"width":320,"height":240}}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let mut bank = ClipBank::new();
    assert_eq!(bank.add_samples(Box::new([0.25; 128])).unwrap(), ClipId(0));
    app.set_audio(AudioHandle::null(bank.into_shared()));
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let module = vm
        .load_module(
            "audio.luau",
            r#"return { step = function()
                assert(mp.play_sfx(0) == true)
                assert(mp.play_sfx(0, 0.5, 1.25, 'music') == true)
                assert(mp.play_note('triangle', 440, 0.001, 0.25, 'sfx') == true)
            end }"#,
        )
        .unwrap();
    let step: mlua::Function = module.get("step").unwrap();
    let mut out = [0.0; 1024];
    let mut run = |count| -> Result<(), ScriptError> {
        for _ in 0..count {
            with_app_scope(&mut app, || vm.call::<_, ()>(&step, (), "audio.luau"))?;
            assert!(app.audio_mut().unwrap().render_null(&mut out));
            assert!(out.iter().any(|sample| *sample != 0.0));
        }
        Ok(())
    };
    run(60).unwrap();
    measure(&vm, || run(600));
}

#[test]
fn warmed_storage_flush_queue_drain_and_poll_use_zero_rust_and_lua_bytes() {
    use mp_runtime::host_requests::drain_memory_storage;

    let scene =
        serde_json::from_str(r#"{"name":"flush","canvas":{"width":320,"height":240}}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let module = vm
        .load_module(
            "flush.luau",
            r#"return {
                queue = function()
                    assert(mp.storage_flush() == true)
                    assert(mp.storage_poll() == nil)
                end,
                poll = function()
                    local status, key, detail = mp.storage_poll()
                    assert(status == 'flushed' and key == '' and detail == nil)
                    local s, k, d = mp.storage_poll()
                    assert(s == nil and k == nil and d == nil)
                end,
            }"#,
        )
        .unwrap();
    let queue: mlua::Function = module.get("queue").unwrap();
    let poll: mlua::Function = module.get("poll").unwrap();
    let mut run = |count| -> Result<(), ScriptError> {
        for _ in 0..count {
            with_app_scope(&mut app, || vm.call::<_, ()>(&queue, (), "flush.luau"))?;
            drain_memory_storage(&mut app);
            with_app_scope(&mut app, || vm.call::<_, ()>(&poll, (), "flush.luau"))?;
        }
        Ok(())
    };
    run(60).unwrap();
    measure(&vm, || run(600));
    assert_eq!(app.dropped_storage_count(), 0);
    assert_eq!(app.dropped_storage_reply_count(), 0);
    assert_eq!(app.tick(), 0);
}
