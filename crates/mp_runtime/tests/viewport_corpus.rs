//! Hit-test corpus for unified `ViewportMode` (`CR-02`).
//!
//! Verifies `<= 1 px` agreement between `viewport_rect`, `physical_to_canvas`,
//! and `physical_insets_to_canvas` across phone profiles in both `Letterbox`
//! and `EdgeToEdge` modes, and proves `EdgeToEdge` never zeros safe-area insets.

use mp_platform::SafeAreaInsets;
use mp_runtime::viewport::{
    ViewportMode, physical_insets_to_canvas, physical_to_canvas, viewport_rect,
};

const PROFILES: &[[u32; 2]] = &[[1080, 2340], [1080, 1920], [1440, 3200], [1080, 2400]];

#[test]
fn letterbox_and_edge_to_edge_round_trip_within_one_pixel() {
    let canvas = [360.0_f32, 640.0_f32];
    let sample_points = [
        [0.0_f32, 0.0_f32],
        [180.0, 320.0],
        [40.0, 60.0],
        [320.0, 580.0],
        [360.0, 640.0],
    ];

    for &surface in PROFILES {
        for mode in [ViewportMode::Letterbox, ViewportMode::EdgeToEdge] {
            let vp = viewport_rect(mode, surface, canvas);
            assert!(vp[2] > 0.0 && vp[3] > 0.0);

            for &[cx, cy] in &sample_points {
                let px = vp[0] + (cx / canvas[0]) * vp[2];
                let py = vp[1] + (cy / canvas[1]) * vp[3];
                let mapped = physical_to_canvas(mode, [px, py], surface, canvas)
                    .expect("in-viewport point must map to canvas");
                assert!(
                    (mapped[0] - cx).abs() <= 1.0 && (mapped[1] - cy).abs() <= 1.0,
                    "mode={mode:?} surface={surface:?} expected=({cx},{cy}) got={mapped:?}"
                );
            }
        }
    }
}

#[test]
fn edge_to_edge_never_zeros_non_zero_safe_area_insets() {
    let canvas = (360_u32, 640_u32);
    let physical = SafeAreaInsets::new(12, 96, 12, 144);

    for &surface in PROFILES {
        let converted =
            physical_insets_to_canvas(ViewportMode::EdgeToEdge, physical, surface, canvas);
        assert!(converted.left > 0, "left inset zeroed for {surface:?}");
        assert!(converted.top > 0, "top inset zeroed for {surface:?}");
        assert!(converted.right > 0, "right inset zeroed for {surface:?}");
        assert!(converted.bottom > 0, "bottom inset zeroed for {surface:?}");
    }
}

#[test]
fn letterbox_rejects_touches_in_bar_margins() {
    let canvas = [360.0_f32, 640.0_f32];
    let surface = [1080_u32, 2400_u32]; // vertical letterbox bars: y in [0..240) and (2160..2400]
    assert!(physical_to_canvas(ViewportMode::Letterbox, [540.0, 50.0], surface, canvas).is_none());
    assert!(physical_to_canvas(ViewportMode::EdgeToEdge, [540.0, 50.0], surface, canvas).is_some());
}
