use super::*;

fn raw(id: u32, phase: PointerPhase, physical: [f32; 2], backing: [u32; 2]) -> RawPointer {
    RawPointer {
        pointer_id: id,
        phase,
        physical,
        backing_size: backing,
        timestamp_us: 0,
        is_primary: false,
    }
}

fn raw_primary(id: u32, phase: PointerPhase, physical: [f32; 2], backing: [u32; 2]) -> RawPointer {
    RawPointer {
        is_primary: true,
        ..raw(id, phase, physical, backing)
    }
}

#[test]
fn overflow_full_of_moves_preserves_up_and_cancel() {
    let mut q = PointerQueue::new();
    q.pointer_down(raw(1, PointerPhase::Down, [10.0, 10.0], [100, 100]));
    q.pointer_down(raw(2, PointerPhase::Down, [20.0, 20.0], [100, 100]));
    for i in 0..MAX_PENDING {
        let pid = (i as u32) + 10;
        let sample = raw(pid, PointerPhase::Move, [i as f32, 0.0], [100, 100]);
        q.active.insert(pid, sample);
        q.pending.push_back(sample);
    }
    q.pointer_up(raw(1, PointerPhase::Up, [11.0, 11.0], [100, 100]));
    q.pointer_cancel(raw(2, PointerPhase::Cancel, [21.0, 21.0], [100, 100]));
    assert!(
        q.pending
            .iter()
            .any(|e| e.pointer_id == 1 && e.phase == PointerPhase::Up)
    );
    assert!(
        q.pending
            .iter()
            .any(|e| e.pointer_id == 2 && e.phase == PointerPhase::Cancel)
    );
}

#[test]
fn overflow_full_of_terminals_never_evicts_release_or_strands_down() {
    let mut q = PointerQueue::new();
    for i in 0..MAX_PENDING {
        q.pending
            .push_back(raw(i as u32, PointerPhase::Up, [0.0, 0.0], [100, 100]));
    }
    q.pointer_down(raw(999, PointerPhase::Down, [5.0, 5.0], [100, 100]));
    assert_eq!(q.pending.len(), MAX_PENDING);
    assert!(!q.active.contains_key(&999));
    assert!(q.pending.iter().all(|e| e.phase == PointerPhase::Up));
}

#[test]
fn mid_queue_resize_uses_recorded_backing_dimensions() {
    let mut q = PointerQueue::new();
    q.pointer_down(raw(1, PointerPhase::Down, [50.0, 50.0], [200, 100]));
    let after_resize =
        CanvasMapping::new([100, 200], fit_viewport_box(100, 200, 1.0), [100.0, 100.0]);
    let mapped = q.drain_mapped(&after_resize);
    assert_eq!(mapped.len(), 1);
    assert!((mapped[0].x - 0.0).abs() < 1e-4, "{:?}", mapped[0]);
    assert!((mapped[0].y - 50.0).abs() < 1e-4, "{:?}", mapped[0]);
}

#[test]
fn blur_cancel_all_emits_cancel_for_active_pointers() {
    let mut q = PointerQueue::new();
    q.pointer_down(raw(1, PointerPhase::Down, [10.0, 20.0], [100, 100]));
    q.pointer_move(raw(1, PointerPhase::Move, [30.0, 40.0], [100, 100]));
    q.pointer_down(raw(2, PointerPhase::Down, [50.0, 60.0], [100, 100]));
    q.cancel_all();
    assert!(q.active.is_empty());
    let mapping = CanvasMapping::new([100, 100], fit_viewport_box(100, 100, 1.0), [100.0, 100.0]);
    let mapped = q.drain_mapped(&mapping);
    let cancels: Vec<_> = mapped
        .iter()
        .filter(|m| m.phase == PointerPhase::Cancel)
        .collect();
    assert_eq!(cancels.len(), 2);
    assert_eq!(cancels[0].pointer_id, 1);
    assert!((cancels[0].x - 30.0).abs() < 1e-4);
    assert!((cancels[0].y - 40.0).abs() < 1e-4);
    assert_eq!(cancels[1].pointer_id, 2);
}

#[test]
fn primary_browser_mouse_normalizes_to_zero_and_hover_cursor_tracks() {
    let mut q = PointerQueue::new();
    let mapping = CanvasMapping::new([100, 100], fit_viewport_box(100, 100, 1.0), [100.0, 100.0]);
    q.pointer_move(raw_primary(1, PointerPhase::Move, [25.0, 75.0], [100, 100]));
    assert!(q.drain_mapped(&mapping).is_empty());
    assert_eq!(q.take_cursor(&mapping), Some(Some([25.0, 75.0])));
    q.cursor_leave();
    assert_eq!(q.take_cursor(&mapping), Some(None));

    // Chrome emits pointer_id = 1 with is_primary = true for mouse.
    q.pointer_down(raw_primary(1, PointerPhase::Down, [10.0, 10.0], [100, 100]));
    q.pointer_down(raw(2, PointerPhase::Down, [20.0, 20.0], [100, 100]));
    q.pointer_up(raw_primary(1, PointerPhase::Up, [10.0, 10.0], [100, 100]));
    let mapped = q.drain_mapped(&mapping);
    assert_eq!(mapped[0].pointer_id, 0);
    assert_ne!(mapped[1].pointer_id, 0);
    assert_eq!(mapped[2].pointer_id, 0);
}
