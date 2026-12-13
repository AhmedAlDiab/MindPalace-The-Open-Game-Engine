use mp_runtime::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
thread_local! { static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
static BYTES: AtomicUsize = AtomicUsize::new(0);
struct Allocator;
// SAFETY: requests retain System's allocation contract.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.try_with(|c| c.get()).unwrap_or(false) {
            BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNTING.try_with(|c| c.get()).unwrap_or(false) {
            BYTES.fetch_add(size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
struct Assets;
impl mp_platform::AssetSource for Assets {
    fn read_bytes(&self, _: &std::path::Path) -> std::io::Result<Vec<u8>> {
        Ok(br#"{"version":1,"image":"atlas.rgba","width":32,"height":16,"frames":{"a":{"x":0,"y":0,"w":16,"h":16},"b":{"x":16,"y":0,"w":16,"h":16}}}"#.to_vec())
    }
}
#[test]
fn choreography_allocates_zero_heap_bytes() {
    let scene = serde_json::from_str(r#"{"name":"motion","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{},"SpriteRenderer":{"atlas":"motion.atlas.json","frame":"a"}}}]}"#).unwrap();
    let mut app =
        GameApp::from_scene_with_source(scene, 42, std::sync::Arc::new(Assets), "main.scene.json")
            .unwrap();
    let mut spring = Spring1d::new(0., SpringConfig::snappy()).unwrap();
    spring.set_target(1.);
    let mut quads = Vec::with_capacity(512);
    let clip = app
        .flipbooks_mut()
        .register_clip(FlipbookClip {
            atlas: "motion.atlas.json".into(),
            frames: vec!["a".into(), "b".into()],
            fps: 3840.,
            looping: true,
            z_layer: 0.,
        })
        .unwrap();
    let machine = AnimStateMachine::new()
        .state(0, AnimState::new(clip).marker(0, 1))
        .state(1, AnimState::new(clip))
        .transition(0, 1, 1);
    let handle = app.start_animation(StableId(1), machine, 0).unwrap();
    for _ in 1..32 {
        app.start_animation(StableId(1), machine, 0).unwrap();
    }
    app.step();
    app.quads_into(&mut quads);
    assert_eq!(
        quads.len(),
        33,
        "managed playback must emit real atlas quads"
    );
    COUNTING.with(|c| c.set(true));
    for tick in 0..2000 {
        app.anim_sms_mut().set_state(handle, 0).unwrap();
        app.anim_sms_mut().trigger(handle, 1).unwrap();
        if tick % 30 == 0 {
            let spec = TweenSpec::new(
                StableId(1),
                TweenProperty::Position,
                [0.; 4],
                [1.; 4],
                0.1,
                Easing::Linear,
            )
            .unwrap();
            for tag in 0..33 {
                let _ = app
                    .timelines_mut()
                    .start(TweenTimeline::new(tag).then(spec));
            }
            for _ in 0..257 {
                app.tweens_mut().tween(
                    StableId(1),
                    TweenProperty::Alpha,
                    [0.; 4],
                    [1.; 4],
                    0.1,
                    Easing::Linear,
                );
            }
        }
        std::hint::black_box(spring.step(1. / 60.));
        app.step();
        app.quads_into(&mut quads);
        std::hint::black_box(app.completed_timeline_tags());
        std::hint::black_box(app.anim_events());
    }
    COUNTING.with(|c| c.set(false));
    assert!(app.dropped_anim_events() > 0);
    assert_eq!(
        BYTES.load(Ordering::Relaxed),
        0,
        "motion allocated heap bytes"
    );
}
