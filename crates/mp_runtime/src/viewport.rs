//! Fitted, centered canvas coordinates and Android overlay rectangles.
//! Rectangles use `[x, y, width, height]` with a top-left origin.

use mp_platform::SafeAreaInsets;
use serde::{Deserialize, Serialize};

/// Unified viewport coordinate mode shared by touch mapping, safe-area insets,
/// UI layout, and custom `RenderStage` rendering (`CR-02`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportMode {
    /// Preserve authored aspect ratio with centered letterboxing/pillarboxing.
    #[default]
    Letterbox,
    /// Stretch the canvas across the full physical surface (`[0, 0, w, h]`).
    EdgeToEdge,
}

/// Physical viewport rectangle `[x, y, width, height]` for `mode`.
pub fn viewport_rect(mode: ViewportMode, surface: [u32; 2], canvas: [f32; 2]) -> [f32; 4] {
    if surface.contains(&0) || canvas.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return [0.; 4];
    }
    match mode {
        ViewportMode::EdgeToEdge => [0., 0., surface[0] as f32, surface[1] as f32],
        ViewportMode::Letterbox => {
            let scale = canvas_to_physical_scale(surface, canvas);
            if scale == 0. {
                return [0.; 4];
            }
            let offset = canvas_physical_offset(surface, canvas);
            [offset[0], offset[1], canvas[0] * scale, canvas[1] * scale]
        }
    }
}

/// Map a physical surface touch coordinate to canvas space under `mode`.
/// Returns `None` if the point lies outside the active viewport (e.g. letterbox bar).
pub fn physical_to_canvas(
    mode: ViewportMode,
    pos: [f32; 2],
    surface: [u32; 2],
    canvas: [f32; 2],
) -> Option<[f32; 2]> {
    let vp = viewport_rect(mode, surface, canvas);
    if vp[2] <= 0. || vp[3] <= 0. {
        return None;
    }
    let x = (pos[0] - vp[0]) / vp[2] * canvas[0];
    let y = (pos[1] - vp[1]) / vp[3] * canvas[1];
    if (0.0..=canvas[0]).contains(&x) && (0.0..=canvas[1]).contains(&y) {
        Some([x, y])
    } else {
        None
    }
}

/// Convert physical safe-area/banner insets into canvas units under `mode`.
/// In `EdgeToEdge` mode, insets are scaled directly without margin subtraction
/// so status/nav/cutout insets are never zeroed.
pub fn physical_insets_to_canvas(
    mode: ViewportMode,
    insets: SafeAreaInsets,
    surface: [u32; 2],
    canvas: (u32, u32),
) -> SafeAreaInsets {
    if surface.contains(&0) || canvas.0 == 0 || canvas.1 == 0 {
        return SafeAreaInsets::default();
    }
    let authored = [canvas.0 as f32, canvas.1 as f32];
    match mode {
        ViewportMode::EdgeToEdge => {
            let sx = surface[0] as f32 / authored[0];
            let sy = surface[1] as f32 / authored[1];
            let scale_axis = |px: u32, s: f32, limit: u32| {
                if s > 0. {
                    (px as f32 / s).ceil().min(limit as f32) as u32
                } else {
                    0
                }
            };
            SafeAreaInsets::new(
                scale_axis(insets.left, sx, canvas.0),
                scale_axis(insets.top, sy, canvas.1),
                scale_axis(insets.right, sx, canvas.0),
                scale_axis(insets.bottom, sy, canvas.1),
            )
        }
        ViewportMode::Letterbox => {
            let scale = canvas_to_physical_scale(surface, authored);
            if scale == 0. {
                return SafeAreaInsets::default();
            }
            let [margin_x, margin_y] = canvas_physical_offset(surface, authored);
            let convert = |pixels: u32, margin: f32, limit: u32| {
                ((pixels as f32 - margin).max(0.) / scale)
                    .ceil()
                    .min(limit as f32) as u32
            };
            SafeAreaInsets::new(
                convert(insets.left, margin_x, canvas.0),
                convert(insets.top, margin_y, canvas.1),
                convert(insets.right, margin_x, canvas.0),
                convert(insets.bottom, margin_y, canvas.1),
            )
        }
    }
}

/// Physical pixels per canvas unit. Invalid or empty dimensions return zero.
pub fn canvas_to_physical_scale(surface: [u32; 2], canvas: [f32; 2]) -> f32 {
    if surface.contains(&0) || canvas.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return 0.;
    }
    let scale = (surface[0] as f32 / canvas[0]).min(surface[1] as f32 / canvas[1]);
    if scale.is_finite() { scale } else { 0. }
}

/// Canvas units per physical pixel. Invalid or empty dimensions return zero.
pub fn physical_to_canvas_scale(surface: [u32; 2], canvas: [f32; 2]) -> f32 {
    let scale = canvas_to_physical_scale(surface, canvas);
    if scale > 0. { scale.recip() } else { 0. }
}

/// Physical top-left offset of the centered fitted canvas.
pub fn canvas_physical_offset(surface: [u32; 2], canvas: [f32; 2]) -> [f32; 2] {
    let scale = canvas_to_physical_scale(surface, canvas);
    if scale == 0. {
        return [0.; 2];
    }
    [
        (surface[0] as f32 - canvas[0] * scale) * 0.5,
        (surface[1] as f32 - canvas[1] * scale) * 0.5,
    ]
}

/// Convert an authored rectangle to physical pixels, including letterbox offset.
/// Edges round outward and clamp to the surface; invalid rectangles return zero.
pub fn canvas_rect_to_physical(rect: [f32; 4], surface: [u32; 2], canvas: [f32; 2]) -> [i32; 4] {
    let scale = canvas_to_physical_scale(surface, canvas);
    if scale == 0. || rect.iter().any(|v| !v.is_finite()) || rect[2] <= 0. || rect[3] <= 0. {
        return [0; 4];
    }
    let offset = canvas_physical_offset(surface, canvas);
    let edge = |axis: usize, position: f32, upper: bool| {
        let value = position * scale + offset[axis];
        let rounded = if upper { value.ceil() } else { value.floor() };
        rounded.clamp(0., surface[axis].min(i32::MAX as u32) as f32) as i32
    };
    let x = edge(0, rect[0], false);
    let y = edge(1, rect[1], false);
    let right = edge(0, rect[0] + rect[2], true);
    let bottom = edge(1, rect[1] + rect[3], true);
    [
        x,
        y,
        right.saturating_sub(x).max(0),
        bottom.saturating_sub(y).max(0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_and_rects_match_authored_canvas() {
        for (surface, canvas, scale, rect) in [
            ([1080, 1920], [360., 640.], 3., [0, 0, 1080, 1920]),
            ([1440, 3200], [1080., 2400.], 4. / 3., [0, 0, 1440, 3200]),
            ([1080, 2400], [360., 640.], 3., [0, 240, 1080, 1920]),
            ([1440, 1920], [360., 640.], 3., [180, 0, 1080, 1920]),
        ] {
            assert_eq!(canvas_to_physical_scale(surface, canvas), scale);
            assert_eq!(physical_to_canvas_scale(surface, canvas), scale.recip());
            assert_eq!(
                canvas_rect_to_physical([0., 0., canvas[0], canvas[1]], surface, canvas),
                rect
            );
        }
        assert_eq!(
            canvas_rect_to_physical([10., 20., 100., 50.], [1080, 2400], [360., 640.]),
            [30, 300, 300, 150]
        );
    }

    #[test]
    fn rectangles_round_outward_and_clamp() {
        assert_eq!(
            canvas_rect_to_physical([-2., -2., 4.5, 4.5], [100, 100], [100., 100.]),
            [0, 0, 3, 3]
        );
        assert_eq!(
            canvas_rect_to_physical([99.2, 98.8, 20., 20.], [100, 100], [100., 100.]),
            [99, 98, 1, 2]
        );
        for canvas in [[0., 100.], [f32::NAN, 100.], [f32::INFINITY, 100.]] {
            assert_eq!(physical_to_canvas_scale([100, 100], canvas), 0.);
            assert_eq!(
                canvas_rect_to_physical([0., 0., 10., 10.], [100, 100], canvas),
                [0; 4]
            );
        }
        assert_eq!(canvas_to_physical_scale([0, 100], [100., 100.]), 0.);
    }
}
