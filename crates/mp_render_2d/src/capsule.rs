//! M9 capsule / line primitive: a stadium SDF with an optional soft glow.
//!
//! A capsule is the ideal primitive for radial ticks, dial needles, dashed
//! waveforms and underlines: one 160-byte quad, no texture, razor sharp at any
//! DPI. It reuses the SDF slot map (see `shader.rs`):
//!
//! * `uv_min_max.x` — outer half length in canvas pixels (segment + cap).
//! * `corner_radii.x` — cap radius in pixels; the segment half length is
//!   `uv_min_max.x - corner_radii.x`.
//! * `corner_radii.y` — glow feather in pixels (`0` = hard edge).
//! * `border_color` — glow tint, whose alpha scales the halo.
//! * `params.x` — border width; `params.w` — glow strength (`0` = off).
//! * `params.y` — always `0`: the model matrix itself is pre-padded by the
//!   feather, so the halo is never clipped at the quad edge.

use crate::QuadInstance;
use crate::quad::QUAD_SDF_SHAPE_CAPSULE;
use crate::sdf_ext::sdf_ext;

/// Padding added around a glowing capsule so the halo is not clipped.
fn glow_pad(feather: f32) -> f32 {
    feather.max(0.0) + 2.0
}

impl QuadInstance {
    /// A solid capsule centred at `center`, `2 * half_len` long between the cap
    /// centres and `radius` thick, rotated by `rotation` radians.
    ///
    /// `border_width > 0` draws an inset outline in `border`, exactly like the
    /// rounded-box SDF.
    #[allow(clippy::too_many_arguments)]
    pub fn capsule(
        center: [f32; 2],
        half_len: f32,
        radius: f32,
        rotation: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_width: f32,
        z_layer: f32,
    ) -> Self {
        let half_len = half_len.max(0.0);
        let radius = radius.max(0.0001);
        let outer = half_len + radius;
        sdf_ext(
            center,
            [outer, radius],
            [outer, radius],
            rotation,
            radius,
            fill,
            border,
            border_width,
            0.0,
            0.0,
            0.0,
            [0.0, 0.0],
            0.0,
            0.0,
            QUAD_SDF_SHAPE_CAPSULE,
            z_layer,
        )
    }

    /// A capsule with a soft glow in `glow` (its alpha scales the halo).
    ///
    /// `feather` is the halo width in pixels and `strength` (`0.0..=1.0`)
    /// fades it; a zero strength or a zero alpha returns the plain
    /// [`QuadInstance::capsule`] geometry with a zero-size pad.
    #[allow(clippy::too_many_arguments)]
    pub fn capsule_glow(
        center: [f32; 2],
        half_len: f32,
        radius: f32,
        rotation: f32,
        fill: [f32; 4],
        glow: [f32; 4],
        feather: f32,
        strength: f32,
        z_layer: f32,
    ) -> Self {
        let half_len = half_len.max(0.0);
        let radius = radius.max(0.0001);
        let outer = half_len + radius;
        let lit = strength > 0.0 && glow[3] > 0.0 && feather > 0.0;
        let pad = if lit { glow_pad(feather) } else { 0.0 };
        sdf_ext(
            center,
            [outer, radius],
            [outer + pad, radius + pad],
            rotation,
            radius,
            fill,
            glow,
            0.0,
            0.0,
            0.0,
            if lit { feather } else { 0.0 },
            [0.0, 0.0],
            // params.y stays 0: the model matrix carries the padding.
            0.0,
            if lit { strength } else { 0.0 },
            QUAD_SDF_SHAPE_CAPSULE,
            z_layer,
        )
    }

    /// A straight stroke from `from` to `to` that is `thickness` pixels wide,
    /// with round caps. A zero-length line becomes a dot.
    pub fn line(
        from: [f32; 2],
        to: [f32; 2],
        thickness: f32,
        color: [f32; 4],
        z_layer: f32,
    ) -> Self {
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let length = (dx * dx + dy * dy).sqrt();
        let center = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
        Self::capsule(
            center,
            length * 0.5,
            thickness.max(0.0) * 0.5,
            dy.atan2(dx),
            color,
            color,
            0.0,
            z_layer,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quad::QUAD_MODE_SDF;

    #[test]
    fn capsule_encodes_outer_half_length_radius_and_keeps_params_y_free() {
        let quad =
            QuadInstance::capsule([100.0, 50.0], 40.0, 6.0, 0.5, [1.0; 4], [0.0; 4], 2.0, 7.0);
        assert_eq!(quad.mode(), QUAD_MODE_SDF);
        assert_eq!(quad.flags[2], QUAD_SDF_SHAPE_CAPSULE);
        // Outer half length = segment 40 + cap 6; radius rides in corner_radii.x.
        assert_eq!(quad.uv_min_max, [46.0, 6.0, 0.0, 0.0]);
        assert_eq!(quad.corner_radii[0], 6.0);
        assert_eq!(quad.params, [2.0, 0.0, 7.0, 0.0]);
        assert_eq!(core::mem::size_of::<QuadInstance>(), 160);
    }

    #[test]
    fn glow_pads_the_model_but_not_the_true_extents() {
        let quad = QuadInstance::capsule_glow(
            [0.0, 0.0],
            30.0,
            4.0,
            0.0,
            [1.0; 4],
            [1.0, 0.0, 0.0, 0.5],
            6.0,
            0.8,
            1.0,
        );
        assert_eq!(quad.params[1], 0.0, "padding rides in the matrix");
        assert_eq!(quad.params[3], 0.8, "glow strength");
        assert_eq!(quad.corner_radii[1], 6.0, "feather, never uv_rect.w");
        assert_eq!(quad.uv_min_max, [34.0, 4.0, 0.0, 0.0]);
        assert_eq!(quad.border_color, [1.0, 0.0, 0.0, 0.5]);
        // pad = feather + 2 = 8, so the model x-axis is 30 + 4 + 8 = 42.
        let axis_x = (quad.model_matrix[0].powi(2) + quad.model_matrix[1].powi(2)).sqrt();
        assert!((axis_x - 42.0).abs() < 0.01, "axis_x={axis_x}");
    }

    #[test]
    fn zero_strength_glow_is_the_plain_capsule_geometry() {
        let plain = QuadInstance::capsule([5.0, 5.0], 20.0, 3.0, 0.0, [1.0; 4], [0.0; 4], 0.0, 2.0);
        let unlit = QuadInstance::capsule_glow(
            [5.0, 5.0],
            20.0,
            3.0,
            0.0,
            [1.0; 4],
            [1.0, 1.0, 1.0, 0.0],
            6.0,
            0.0,
            2.0,
        );
        // Same shape, no glow: only the (unused) border tint differs.
        assert_eq!(plain.uv_min_max, unlit.uv_min_max);
        assert_eq!(plain.corner_radii, unlit.corner_radii);
        assert_eq!(plain.model_matrix, unlit.model_matrix);
        assert_eq!(unlit.params[3], 0.0);
    }

    #[test]
    fn line_rotates_and_centres_between_its_endpoints() {
        let quad = QuadInstance::line([0.0, 0.0], [60.0, 80.0], 10.0, [1.0; 4], 0.0);
        // Length 100 -> segment half 50, thickness 10 -> radius 5, outer 55.
        assert!((quad.uv_min_max[0] - 55.0).abs() < 0.001);
        assert!((quad.corner_radii[0] - 5.0).abs() < 0.001);
        // Model x-axis is the outer half length and the centre is the midpoint.
        let axis_x = (quad.model_matrix[0].powi(2) + quad.model_matrix[1].powi(2)).sqrt();
        assert!((axis_x - 55.0).abs() < 0.001);
        assert!((quad.model_matrix[12] - 30.0).abs() < 0.001);
        assert!((quad.model_matrix[13] - 40.0).abs() < 0.001);
        // The rotated x axis points along (0.6, 0.8).
        assert!((quad.model_matrix[0] / axis_x - 0.6).abs() < 0.001);
        assert!((quad.model_matrix[1] / axis_x - 0.8).abs() < 0.001);
    }

    #[test]
    fn a_zero_length_line_is_a_dot() {
        let quad = QuadInstance::line([10.0, 20.0], [10.0, 20.0], 4.0, [1.0; 4], 0.0);
        // Outer half = 0 + radius 2.
        assert!((quad.uv_min_max[0] - 2.0).abs() < 0.001);
        assert!((quad.corner_radii[0] - 2.0).abs() < 0.001);
    }
}
