//! Deterministic 2.5D elliptical soft drop-shadow helper.

/// Parameters for a deterministic 2.5D elliptical soft drop shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropShadow {
    /// Ground-plane center `[x, y]` of the shadow ellipse.
    pub center: [f32; 2],
    /// Shadow ellipse dimensions `[width, height]`.
    pub size: [f32; 2],
    /// Shadow opacity in `[0.0, 1.0]`.
    pub alpha: f32,
}

/// Compute a 2.5D elliptical drop shadow that shrinks and fades with elevation.
///
/// Guards non-finite inputs so height, size, and alpha always stay finite and bounded.
pub fn drop_shadow_for_height(
    ground_pos: [f32; 2],
    base_size: [f32; 2],
    height: f32,
    max_height: f32,
    base_alpha: f32,
) -> DropShadow {
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    let center = [finite(ground_pos[0]), finite(ground_pos[1])];
    let safe_max = if max_height.is_finite() && max_height > 0.0 {
        max_height
    } else {
        1.0
    };
    let safe_h = finite(height).clamp(0.0, safe_max);
    let t = safe_h / safe_max;
    let scale = 1.0 - 0.55 * t;
    let w = finite(base_size[0]).max(0.0) * scale;
    let h = finite(base_size[1]).max(0.0) * scale;
    let alpha = finite(base_alpha).clamp(0.0, 1.0) * (1.0 - 0.85 * t);
    DropShadow {
        center,
        size: [w, h],
        alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_shadow_shrinks_and_fades_with_height() {
        let low = drop_shadow_for_height([10.0, 20.0], [40.0, 20.0], 0.0, 100.0, 0.5);
        let mid = drop_shadow_for_height([10.0, 20.0], [40.0, 20.0], 50.0, 100.0, 0.5);
        let high = drop_shadow_for_height([10.0, 20.0], [40.0, 20.0], 100.0, 100.0, 0.5);
        assert_eq!(low.size, [40.0, 20.0]);
        assert!((low.alpha - 0.5).abs() < 1e-5);
        assert!(mid.size[0] < low.size[0] && high.size[0] < mid.size[0]);
        assert!(mid.alpha < low.alpha && high.alpha < mid.alpha);
        let nan =
            drop_shadow_for_height([f32::NAN, 0.0], [40.0, f32::INFINITY], f32::NAN, 0.0, 2.0);
        assert_eq!(nan.center, [0.0, 0.0]);
        assert_eq!(nan.size, [40.0, 0.0]);
        assert_eq!(nan.alpha, 1.0);
    }
}
