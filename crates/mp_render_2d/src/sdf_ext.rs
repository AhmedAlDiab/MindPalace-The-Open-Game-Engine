//! M7 SDF extensions: rings, circular arcs and soft drop shadows, plus the M9
//! capsule/line primitive in `capsule.rs`.
//!
//! These constructors reuse the free slots of the 160-byte [`QuadInstance`]
//! (see the slot map in `shader.rs`): the struct never grows. `flags[2]`
//! selects box/ring/arc/capsule; shadow strength rides in `params.w` (`0.0` in
//! every legacy ctor, so shadow is opt-in with zero visual diff); shadow
//! padding rides in `params.y` and the model matrix is padded by the same
//! amount so feather/offset shadows are not clipped at the quad edge. Arcs keep
//! `params.y` as their sweep instead and never cast shadows (mutually
//! exclusive by construction); capsules pad the model matrix directly and keep
//! `params.y` at `0`.

use crate::QuadInstance;
use crate::quad::{QUAD_MODE_SDF, QUAD_SDF_SHAPE_ARC, QUAD_SDF_SHAPE_BOX, QUAD_SDF_SHAPE_RING};

fn model(center: [f32; 2], half_extent: [f32; 2], rotation: f32) -> [f32; 16] {
    let model = mp_core::Mat4::from_translation(mp_core::Vec3::new(center[0], center[1], 0.0))
        * mp_core::Mat4::from_rotation_z(rotation)
        * mp_core::Mat4::from_scale(mp_core::Vec3::new(half_extent[0], half_extent[1], 1.0));
    model.to_cols_array()
}

/// `feather + max(|offset|) + 2px` of padding around a shadow-casting shape.
fn shadow_pad(feather: f32, offset: [f32; 2]) -> f32 {
    feather.max(0.0) + offset[0].abs().max(offset[1].abs()) + 2.0
}

/// Build one extended SDF quad. Shared by every shape constructor so the slot
/// map stays in a single place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sdf_ext(
    center: [f32; 2],
    half: [f32; 2],
    padded_half: [f32; 2],
    rotation: f32,
    radius: f32,
    fill: [f32; 4],
    border: [f32; 4],
    border_width: f32,
    inner_r: f32,
    start_rad: f32,
    feather: f32,
    offset: [f32; 2],
    pad_or_sweep: f32,
    strength: f32,
    shape: u32,
    z_layer: f32,
) -> QuadInstance {
    QuadInstance {
        model_matrix: model(center, padded_half, rotation),
        uv_min_max: [half[0], half[1], inner_r, start_rad],
        color_rgba: fill,
        corner_radii: [radius, feather.max(0.0), offset[0], offset[1]],
        border_color: border,
        params: [
            border_width.max(0.0),
            pad_or_sweep,
            z_layer,
            strength.clamp(0.0, 1.0),
        ],
        flags: [QUAD_MODE_SDF, 0, shape, 0],
    }
}

impl QuadInstance {
    /// A flat annulus (progress-ring track, badge outline). `color` is
    /// straight-alpha linear RGBA; `inner_r` is clamped below `outer_r`.
    pub fn ring(
        center: [f32; 2],
        outer_r: f32,
        inner_r: f32,
        color: [f32; 4],
        z_layer: f32,
    ) -> Self {
        let outer = outer_r.max(0.0);
        Self::ring_shadowed(
            center,
            outer,
            inner_r.min(outer),
            color,
            color,
            0.0,
            [0.0, 0.0],
            0.0,
            z_layer,
        )
    }

    /// A ring with a soft drop shadow tinted by `shadow_tint` (the border
    /// colour slot). `feather = 0` yields a hard offset shadow.
    #[allow(clippy::too_many_arguments)]
    pub fn ring_shadowed(
        center: [f32; 2],
        outer_r: f32,
        inner_r: f32,
        color: [f32; 4],
        shadow_tint: [f32; 4],
        feather: f32,
        offset: [f32; 2],
        strength: f32,
        z_layer: f32,
    ) -> Self {
        let outer = outer_r.max(0.0);
        let pad = if strength > 0.0 {
            shadow_pad(feather, offset)
        } else {
            0.0
        };
        sdf_ext(
            center,
            [outer, outer],
            [outer + pad, outer + pad],
            0.0,
            0.0,
            color,
            shadow_tint,
            0.0,
            inner_r.max(0.0).min(outer),
            0.0,
            feather,
            offset,
            pad,
            strength,
            QUAD_SDF_SHAPE_RING,
            z_layer,
        )
    }

    /// A circular arc sector with round caps, from `start_rad` sweeping
    /// `sweep_rad` radians (counter-clockwise in canvas space, matching
    /// `atan2(y, x)`). Arcs never cast shadows in M7.
    pub fn arc(
        center: [f32; 2],
        outer_r: f32,
        inner_r: f32,
        start_rad: f32,
        sweep_rad: f32,
        color: [f32; 4],
        z_layer: f32,
    ) -> Self {
        let outer = outer_r.max(0.0);
        sdf_ext(
            center,
            [outer, outer],
            [outer, outer],
            0.0,
            0.0,
            color,
            color,
            0.0,
            inner_r.max(0.0).min(outer),
            start_rad,
            0.0,
            [0.0, 0.0],
            sweep_rad.max(0.0),
            0.0,
            QUAD_SDF_SHAPE_ARC,
            z_layer,
        )
    }

    /// A rounded box with a soft drop shadow in the same draw. The shadow is
    /// tinted by `border` (its alpha scales the shadow), offset in canvas px
    /// and feathered by `feather` px; `strength` 0 disables the shadow and
    /// returns the plain legacy SDF quad.
    #[allow(clippy::too_many_arguments)]
    pub fn sdf_shadowed(
        center: [f32; 2],
        half_extent: [f32; 2],
        rotation: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_width: f32,
        feather: f32,
        offset: [f32; 2],
        strength: f32,
        z_layer: f32,
    ) -> Self {
        if strength <= 0.0 {
            return Self::sdf_with_layer(
                center,
                half_extent,
                rotation,
                radius,
                fill,
                border,
                border_width,
                z_layer,
            );
        }
        let half = [half_extent[0].abs(), half_extent[1].abs()];
        let pad = shadow_pad(feather, offset);
        sdf_ext(
            center,
            half,
            [half[0] + pad, half[1] + pad],
            rotation,
            radius,
            fill,
            border,
            border_width,
            0.0,
            0.0,
            feather,
            offset,
            pad,
            strength,
            QUAD_SDF_SHAPE_BOX,
            z_layer,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quad::QUAD_MODE_SDF;

    #[test]
    fn ring_and_arc_encode_shape_slots() {
        let ring = QuadInstance::ring([0.0, 0.0], 40.0, 28.0, [1.0; 4], 3.0);
        assert_eq!(ring.flags, [QUAD_MODE_SDF, 0, QUAD_SDF_SHAPE_RING, 0]);
        assert_eq!(ring.uv_min_max, [40.0, 40.0, 28.0, 0.0]);
        assert_eq!(ring.params, [0.0, 0.0, 3.0, 0.0]);

        let arc = QuadInstance::arc([0.0, 0.0], 40.0, 28.0, 0.5, 2.0, [1.0; 4], 1.0);
        assert_eq!(arc.flags[2], QUAD_SDF_SHAPE_ARC);
        assert_eq!(arc.uv_min_max[3], 0.5);
        assert_eq!(arc.params[1], 2.0, "sweep rides in params.y");
        assert_eq!(arc.params[3], 0.0, "arcs never cast shadows");
    }

    #[test]
    fn shadow_pads_model_and_keeps_true_half_extents() {
        let quad = QuadInstance::sdf_shadowed(
            [100.0, 100.0],
            [40.0, 20.0],
            0.0,
            8.0,
            [1.0; 4],
            [0.0, 0.0, 0.0, 0.6],
            2.0,
            6.0,
            [3.0, -4.0],
            0.8,
            5.0,
        );
        // pad = 6 + max(3, 4) + 2 = 12
        assert_eq!(quad.params[1], 12.0);
        assert_eq!(quad.params[3], 0.8);
        assert_eq!(
            quad.uv_min_max,
            [40.0, 20.0, 0.0, 0.0],
            "true half extents stay unpadded"
        );
        assert_eq!(quad.corner_radii, [8.0, 6.0, 3.0, -4.0]);
        // Model x-axis length is half_w + pad = 52.
        let axis_x = (quad.model_matrix[0].powi(2) + quad.model_matrix[1].powi(2)).sqrt();
        assert!((axis_x - 52.0).abs() < 0.01, "axis_x={axis_x}");
    }

    #[test]
    fn zero_strength_shadow_is_the_legacy_quad() {
        let plain = QuadInstance::sdf(
            [10.0, 10.0],
            [20.0, 10.0],
            0.0,
            4.0,
            [1.0; 4],
            [0.0; 4],
            1.0,
        );
        let shadowed = QuadInstance::sdf_shadowed(
            [10.0, 10.0],
            [20.0, 10.0],
            0.0,
            4.0,
            [1.0; 4],
            [0.0; 4],
            1.0,
            6.0,
            [3.0, 3.0],
            0.0,
            0.0,
        );
        assert_eq!(plain, shadowed);
    }
}
