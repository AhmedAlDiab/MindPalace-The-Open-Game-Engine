use super::*;

#[test]
fn timeline_tracks_average_and_p99() {
    let mut timeline = FrameTimeline::new();
    for _ in 0..10 {
        timeline.push(10.0);
    }
    timeline.push(200.0);
    assert!((timeline.average() - (300.0 / 11.0)).abs() < 0.01);
    assert_eq!(timeline.p99(), 200.0);
    assert_eq!(timeline.len(), 11);
}

#[test]
fn flags_parse_from_cli_names() {
    let flags = OverlayFlags::from_names(["safe-area", "fps", "ui"]);
    assert!(flags.safe_area && flags.frame_time && flags.ui_rects);
    assert!(!flags.collisions);
    assert!(!OverlayFlags::default().any());
}

#[test]
fn disabled_flags_add_no_quads() {
    let mut batch = QuadBatch::with_capacity(64);
    batch.clear();
    let timeline = FrameTimeline::new();
    push_overlay_quads(
        OverlayFlags::default(),
        SafeAreaInsets::new(10, 20, 10, 20),
        [400.0, 800.0],
        None,
        &[],
        &timeline,
        &mut batch,
    );
    assert!(batch.is_empty());
}

#[test]
fn safe_area_and_collisions_add_quads() {
    let mut batch = QuadBatch::with_capacity(64);
    batch.clear();
    let timeline = FrameTimeline::new();
    let bounds = [Aabb2d::new([100.0, 100.0], [200.0, 160.0])];
    let flags = OverlayFlags {
        safe_area: true,
        collisions: true,
        ..OverlayFlags::default()
    };
    push_overlay_quads(
        flags,
        SafeAreaInsets::new(30, 60, 30, 90),
        [400.0, 800.0],
        None,
        &bounds,
        &timeline,
        &mut batch,
    );
    assert!(batch.instances().len() >= 5);
}

#[test]
fn safe_area_side_bands_are_inset_by_top_and_bottom() {
    let mut batch = QuadBatch::with_capacity(64);
    batch.clear();
    let timeline = FrameTimeline::new();
    let flags = OverlayFlags {
        safe_area: true,
        ..OverlayFlags::default()
    };
    // Canvas height equals top + bottom, so the side bands collapse and
    // only the two full-width bands remain: proof the corners are not
    // drawn twice.
    push_overlay_quads(
        flags,
        SafeAreaInsets::new(40, 30, 40, 30),
        [400.0, 60.0],
        None,
        &[],
        &timeline,
        &mut batch,
    );
    assert_eq!(batch.instances().len(), 2);
}

#[test]
fn tiny_canvas_skips_the_frame_timeline() {
    let mut batch = QuadBatch::with_capacity(64);
    batch.clear();
    let mut timeline = FrameTimeline::new();
    for _ in 0..8 {
        timeline.push(16.0);
    }
    let flags = OverlayFlags {
        frame_time: true,
        ..OverlayFlags::default()
    };
    // 22 px wide: the unguarded formula gives width = 320.min(22 - 20) = 2 px,
    // so the old code drew a squashed 2 px timeline; the guard must skip it.
    push_overlay_quads(
        flags,
        SafeAreaInsets::ZERO,
        [22.0, 800.0],
        None,
        &[],
        &timeline,
        &mut batch,
    );
    assert!(batch.is_empty(), "degenerate canvas must skip the timeline");
}
