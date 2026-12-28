//! Portable CSS-box and DPR backing-store dimension helpers for the browser host.

pub(crate) fn usable(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Resolve the canvas CSS size from its own bounding rect, falling back per axis
/// to the viewport size only when that rect axis is missing or non-positive.
pub(crate) fn resolve_css_size(rect: Option<[f64; 4]>, viewport: (f64, f64)) -> (f64, f64) {
    let [_, _, rw, rh] = rect.unwrap_or([0.0; 4]);
    let w = if usable(rw) {
        rw
    } else if usable(viewport.0) {
        viewport.0
    } else {
        1.0
    };
    let h = if usable(rh) {
        rh
    } else if usable(viewport.1) {
        viewport.1
    } else {
        1.0
    };
    (w, h)
}

/// Scale a CSS dimension by DPR and clamp to `[1, max_dim]`.
pub(crate) fn scale_dimension(css: f64, dpr: f64, max_dim: u32) -> u32 {
    let scaled = (css * dpr).round();
    if !css.is_finite() || !scaled.is_finite() || scaled < 1.0 {
        return 1;
    }
    scaled.min(f64::from(max_dim.max(1))) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_css_box_wins_over_viewport() {
        assert_eq!(
            resolve_css_size(Some([10.0, 20.0, 640.0, 360.0]), (1920.0, 1080.0)),
            (640.0, 360.0)
        );
    }

    #[test]
    fn single_zero_axis_falls_back_independently() {
        assert_eq!(
            resolve_css_size(Some([0.0, 0.0, 0.0, 300.0]), (800.0, 600.0)),
            (800.0, 300.0)
        );
        assert_eq!(
            resolve_css_size(Some([0.0, 0.0, 400.0, f64::NAN]), (800.0, 600.0)),
            (400.0, 600.0)
        );
        assert_eq!(resolve_css_size(None, (0.0, -5.0)), (1.0, 1.0));
    }

    #[test]
    fn scale_dimension_clamps_to_bounds() {
        assert_eq!(scale_dimension(640.0, 2.0, 4096), 1280);
        assert_eq!(scale_dimension(5000.0, 2.0, 4096), 4096);
        assert_eq!(scale_dimension(0.0, 2.0, 4096), 1);
        assert_eq!(scale_dimension(f64::NAN, 2.0, 4096), 1);
    }
}
