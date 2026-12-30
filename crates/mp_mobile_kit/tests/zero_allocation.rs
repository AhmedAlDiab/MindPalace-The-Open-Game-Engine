//! Allocation guard for warmed `mp_mobile_kit` hot-loop helpers (10th suite).

use std::alloc::{GlobalAlloc, Layout, System};

use mp_core::DeterministicRng;
use mp_mobile_kit::prelude::*;
use mp_runtime::GameApp;
use mp_runtime::ui::Spotlight;
use mp_ui::UIRect;

thread_local! {
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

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

// SAFETY: forwards to System allocator with unchanged layouts and pointers.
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

#[test]
fn mobile_kit_hot_helpers_allocate_zero_heap_bytes() {
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"za","canvas":{"width":320,"height":480,"background":[0,0,0,1]},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 7).unwrap();
    let mut flow: AppFlow<FlowScreen> = AppFlow::new(FlowScreen::Tutorial);
    let mut pacing = AdPacingPolicy::new(AdPacingConfig::default());
    let mut tut: TutorialSequencer<4> = TutorialSequencer::new();
    tut.push_step(TutorialStep {
        id: 1,
        target: UIRect {
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 40.0,
        },
    });
    let mut spot = Spotlight::new();
    let sched = Fsrs6::with_defaults();
    let mut card = FsrsCard::default();
    let mut ghost: GhostRecorder<[f32; 2], 16> = GhostRecorder::new();
    let mut trio: MultiAgentTrail<u32, 3, 16> = MultiAgentTrail::new();
    let mut bag: DraftBag<u16, 8> = DraftBag::new();
    for i in 0..8 {
        bag.push(i, (i + 1) as f32);
    }
    let mut rng = DeterministicRng::new(42);
    let mut undo: UndoStack<u32, 8> = UndoStack::new();
    let mut ramp = HapticRamp::new(0.05);
    let mut buf = [0u8; 64];
    let mut handoff = [[0.0f32; 2]; 4];
    let mut joy = VirtualJoystick::new([40.0, 40.0], 30.0, 0.15, true, [0.0, 0.0, 120.0, 120.0]);
    let mut buttons = ActionButtonCluster::new([
        ActionButtonZone::new([220.0, 220.0], 28.0),
        ActionButtonZone::new([270.0, 200.0], 28.0),
        ActionButtonZone::default(),
        ActionButtonZone::default(),
    ]);

    // Warm up every path before measuring.
    flow.push(FlowScreen::Play);
    let _ = flow.on_back_flow(false);
    let _ = flow.on_back_flow(false);
    let _ = pacing.tick(0.016);
    tut.sync_spotlight(&mut spot);
    tut.sync_ad_pacing(&mut pacing);
    card = sched.review(card, Rating::Good, 1_767_225_600).card;
    ghost.push([1.0, 2.0]);
    trio.push_frame([1, 2, 3]);
    let _ = bag.draw_weighted(&mut rng);
    bag.reset_discard();
    undo.push(1);
    let _ = undo.undo();
    let _ = ramp.trigger(0.1, 0.4, &mut app);
    let _ = app.take_haptics().count();
    let n = encode_ghost_into(b"payload", 1, &mut buf).unwrap();
    let _ = decode_ghost(&buf[..n]).unwrap();

    let (guard, start) = begin();
    for i in 1..=120u32 {
        flow.push(FlowScreen::Play);
        let _ = flow.on_back_flow(i.is_multiple_of(5));
        if flow.current() == Some(FlowScreen::Pause) {
            let _ = flow.on_back_flow(false);
        }
        flow.pop();
        let _ = pacing.tick(1.0 / 60.0);
        tut.sync_spotlight(&mut spot);
        tut.sync_ad_pacing(&mut pacing);
        card = sched
            .review(card, Rating::Good, 1_767_225_600 + i as i64 * 60)
            .card;
        ghost.push([i as f32, i as f32 * 0.5]);
        let _ = ghost.handoff_slice(&mut handoff);
        trio.push_frame([i, i + 1, i + 2]);
        bag.shuffle(&mut rng);
        let _ = bag.draw();
        bag.reset_discard();
        undo.push(i);
        if i.is_multiple_of(3) {
            let _ = undo.undo();
            let _ = undo.redo();
        }
        let _ = ramp.trigger(i as f32 * 0.02, 0.5, &mut app);
        let _ = app.take_haptics().count();
        let written = encode_ghost_into(b"payload", 1, &mut buf).unwrap();
        let _ = decode_ghost(&buf[..written]).unwrap();
        joy.handle_touch(1, mp_runtime::TouchPhase::Down, 40.0, 40.0);
        joy.handle_touch(1, mp_runtime::TouchPhase::Move, 65.0, 40.0);
        let _ = joy.axis();
        joy.handle_touch(1, mp_runtime::TouchPhase::Up, 65.0, 40.0);
        buttons.begin_tick();
        buttons.handle_touch(2, mp_runtime::TouchPhase::Down, 220.0, 220.0);
        let _ = buttons.is_just_pressed(0);
        buttons.handle_touch(2, mp_runtime::TouchPhase::Up, 220.0, 220.0);
    }
    let allocated = end(guard) - start;
    assert_eq!(allocated, 0, "expected 0 allocations, got {allocated}");
}
