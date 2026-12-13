//! Fitted, centered canvas coordinates and Android overlay rectangles.
//! Rectangles use `[x, y, width, height]` with a top-left origin.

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
