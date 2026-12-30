//! One 176-byte instance per quad, GLES3-safe.
//!
//! The batch is uploaded as a **vertex instance buffer** and expanded with
//! `@builtin(vertex_index)` (six vertices per quad). No storage buffers are
//! used, so devices limited to GLES3/WebGL2 can render it.
//!
//! The layout is deliberately 16-byte aligned: every field starts on a `vec4`
//! boundary and the whole struct is a multiple of 16 bytes. The first four
//! `f32` of [`QuadInstance::model_matrix`] are the first column of a
//! column-major `mat4x4<f32>`.
//!
//! A single WGSL module switches on `flags.x`:
//!
//! | mode | constant | meaning |
//! |------|----------|---------|
//! | `0` | [`QUAD_MODE_SPRITE`] | textured sprite |
//! | `1` | [`QUAD_MODE_SDF`] | procedural signed-distance-field shape |
//! | `2` | [`QUAD_MODE_NINE_SLICE`] | textured 9-slice |
//! | `3` | [`QUAD_MODE_MSDF`] | multi-channel signed-distance-field text |

/// Instance mode: textured sprite.
pub const QUAD_MODE_SPRITE: u32 = 0;
/// Instance mode: signed-distance-field shape.
pub const QUAD_MODE_SDF: u32 = 1;
/// Instance mode: textured nine-slice.
pub const QUAD_MODE_NINE_SLICE: u32 = 2;
/// Instance mode: MSDF text.
pub const QUAD_MODE_MSDF: u32 = 3;

/// SDF sub-shape selectors carried in `flags[2]` for mode [`QUAD_MODE_SDF`].
/// `0` rounded box (legacy), `1` ring, `2` arc, `3` capsule. Legacy ctors
/// write `0`.
pub const QUAD_SDF_SHAPE_BOX: u32 = 0;
/// Ring (annulus) SDF shape; inner radius rides in `uv_min_max.z`.
pub const QUAD_SDF_SHAPE_RING: u32 = 1;
/// Circular-arc SDF shape; start rides in `uv_min_max.w`, sweep in `params.y`.
pub const QUAD_SDF_SHAPE_ARC: u32 = 2;
/// Capsule (line with round caps) SDF shape. `uv_min_max.xy` hold the true
/// half length and cap radius; the model matrix is padded by any glow feather,
/// so `params.y` stays `0` and the halo fits inside the quad.
pub const QUAD_SDF_SHAPE_CAPSULE: u32 = 3;
/// Analytical ellipse SDF shape using `uv_min_max.xy` as half axes `[rx, ry]`.
pub const QUAD_SDF_SHAPE_ELLIPSE: u32 = 4;
/// Analytical regular hexagon SDF shape using `min(uv_min_max.x, uv_min_max.y)` as inradius.
pub const QUAD_SDF_SHAPE_HEXAGON: u32 = 5;

/// Backwards-compatible alias used by the M1 scene path.
pub const QUAD_FLAG_SDF: u32 = QUAD_MODE_SDF;
/// Backwards-compatible alias.
pub const QUAD_FLAG_SPRITE: u32 = QUAD_MODE_SPRITE;
/// Backwards-compatible alias.
pub const QUAD_FLAG_MSDF_TEXT: u32 = QUAD_MODE_MSDF;

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
/// Quad instance.
pub struct QuadInstance {
    /// 0..64 — translate * rotate * scale(half_extent)
    pub model_matrix: [f32; 16],
    /// 64..80 — sprite/MSDF/9-slice: `[u0, v0, u1, v1]`; SDF: `[half_w, half_h, 0, 0]`.
    pub uv_min_max: [f32; 4],
    /// 80..96 — straight-alpha linear RGBA.
    pub color_rgba: [f32; 4],
    /// 96..112 — SDF: `[corner_radius, 0, 0, 0]`; 9-slice: normalized UV
    /// insets `[left, top, right, bottom]` inside `uv_min_max`.
    pub corner_radii: [f32; 4],
    /// 112..128 — SDF border colour; 9-slice stores its draw-order layer in
    /// `.x`; unused by other textured modes.
    pub border_color: [f32; 4],
    /// 128..144 — SDF: `[border_thickness, aa_px, z_layer, 0]`;
    /// 9-slice: destination border pixels `[left, top, right, bottom]`;
    /// MSDF: `[px_range, 0, z_layer, 0]`; sprite: `[0, 0, z_layer, 0]`.
    pub params: [f32; 4],
    /// 144..160 — `[mode, atlas_id, blend, 0]`.
    pub flags: [u32; 4],
    /// 160..176 — clip rectangle `[x, y, width, height]` in logical canvas
    /// pixels when `flags[3]` bit 1 is set; zeroed when unused.
    pub clip_rect: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<QuadInstance>() == 176);
const _: () = assert!(core::mem::align_of::<QuadInstance>() == 16);

impl QuadInstance {
    /// Keep this instance in logical screen space, independent of the camera.
    pub fn set_screen_space(&mut self, enabled: bool) {
        self.flags[3] = (self.flags[3] & !1) | u32::from(enabled);
    }

    /// Set or clear the clip rectangle `[x, y, width, height]` in canvas pixels.
    /// Uses `flags[3]` bit 1; preserves the screen-space bit and blend bits.
    pub fn set_clip_rect(&mut self, rect: Option<[f32; 4]>) {
        match rect {
            Some(rect) => {
                self.clip_rect = rect;
                self.flags[3] |= 2;
            }
            None => {
                self.clip_rect = [0.0; 4];
                self.flags[3] &= !2;
            }
        }
    }

    /// Set the per-batch blend mode stored in `flags[3]` bits `2..4`.
    pub fn set_blend_mode(&mut self, blend: crate::blend::BlendMode2D) {
        self.flags[3] = (self.flags[3] & !(0x3 << 2)) | ((blend as u32 & 0x3) << 2);
    }

    /// Read the per-batch blend mode stored in `flags[3]` bits `2..4`.
    pub fn blend_mode(&self) -> crate::blend::BlendMode2D {
        crate::blend::BlendMode2D::from_bits(self.flags[3] >> 2)
    }

    /// Set the SDF sub-shape selector in `flags[2]` (only meaningful for [`QUAD_MODE_SDF`]).
    pub fn set_sdf_shape(&mut self, kind: u32) {
        self.flags[2] = kind;
    }

    /// Set the sprite hit-flash tint `[r, g, b, mix]` stored in `border_color`
    /// (unused by [`QUAD_MODE_SPRITE`]).
    pub fn set_flash_color(&mut self, color: [f32; 4]) {
        self.border_color = color;
    }

    /// Set the intra-layer `depth_hint` sort key in `flags[2]` for non-SDF quads.
    pub fn set_depth_hint(&mut self, hint: i32) {
        if self.flags[0] != QUAD_MODE_SDF {
            self.flags[2] = hint as u32;
        }
    }

    /// Return a copy with an explicit intra-layer `depth_hint` sort key.
    pub fn with_depth_hint(mut self, hint: i32) -> Self {
        self.set_depth_hint(hint);
        self
    }

    /// Read the intra-layer `depth_hint` sort key (`0` for SDF quads).
    pub fn depth_hint(&self) -> i32 {
        if self.flags[0] == QUAD_MODE_SDF {
            0
        } else {
            self.flags[2] as i32
        }
    }
    /// Build a centred SDF shape. `half_extent` is in canvas pixels; colours
    /// are straight-alpha linear RGBA.
    pub fn sdf(
        center: [f32; 2],
        half_extent: [f32; 2],
        rotation: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_width: f32,
    ) -> Self {
        Self::sdf_with_layer(
            center,
            half_extent,
            rotation,
            radius,
            fill,
            border,
            border_width,
            0.0,
        )
    }

    /// Like [`QuadInstance::sdf`] with an explicit draw-order layer.
    #[allow(clippy::too_many_arguments)]
    pub fn sdf_with_layer(
        center: [f32; 2],
        half_extent: [f32; 2],
        rotation: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_width: f32,
        z_layer: f32,
    ) -> Self {
        let half_w = half_extent[0].abs();
        let half_h = half_extent[1].abs();
        Self {
            model_matrix: model(center, [half_w, half_h], rotation),
            uv_min_max: [half_w, half_h, 0.0, 0.0],
            color_rgba: fill,
            corner_radii: [radius, 0.0, 0.0, 0.0],
            border_color: border,
            params: [border_width.max(0.0), 1.0, z_layer, 0.0],
            flags: [QUAD_MODE_SDF, 0, 0, 0],
            clip_rect: [0.0; 4],
        }
    }

    /// A circle marker, handy for pointer visualisation in the preview.
    pub fn circle(center: [f32; 2], radius: f32, color: [f32; 4]) -> Self {
        Self::sdf(center, [radius, radius], 0.0, radius, color, color, 0.0)
    }

    /// Build a textured sprite. `size` is the full destination size in canvas
    /// pixels; `uv_rect` is `[u0, v0, u1, v1]` in normalized atlas space.
    #[allow(clippy::too_many_arguments)]
    pub fn sprite(
        center: [f32; 2],
        size: [f32; 2],
        rotation: f32,
        uv_rect: [f32; 4],
        color: [f32; 4],
        atlas_id: u32,
        z_layer: f32,
    ) -> Self {
        Self {
            model_matrix: model(center, half_size(size), rotation),
            uv_min_max: uv_rect,
            color_rgba: color,
            corner_radii: [0.0; 4],
            border_color: [0.0; 4],
            params: [0.0, 0.0, z_layer, 0.0],
            flags: [QUAD_MODE_SPRITE, atlas_id, 0, 0],
            clip_rect: [0.0; 4],
        }
    }

    /// Build a 9-slice quad.
    ///
    /// * `uv_rect` is the source frame in normalized atlas space.
    /// * `uv_insets` are the normalized insets *inside that frame*:
    ///   `[left, top, right, bottom]`.
    /// * `border_pixels` are the destination border sizes in canvas pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn nine_slice(
        center: [f32; 2],
        size: [f32; 2],
        rotation: f32,
        uv_rect: [f32; 4],
        uv_insets: [f32; 4],
        border_pixels: [f32; 4],
        color: [f32; 4],
        atlas_id: u32,
        z_layer: f32,
    ) -> Self {
        Self {
            model_matrix: model(center, half_size(size), rotation),
            uv_min_max: uv_rect,
            color_rgba: color,
            corner_radii: uv_insets,
            // params carries the four destination borders, so the layer lives
            // in the otherwise-unused border colour.
            border_color: [z_layer, 0.0, 0.0, 0.0],
            params: [
                border_pixels[0].max(0.0),
                border_pixels[1].max(0.0),
                border_pixels[2].max(0.0),
                border_pixels[3].max(0.0),
            ],
            flags: [QUAD_MODE_NINE_SLICE, atlas_id, 0, 0],
            clip_rect: [0.0; 4],
        }
    }

    /// Build an MSDF glyph quad.
    #[allow(clippy::too_many_arguments)]
    pub fn msdf(
        center: [f32; 2],
        size: [f32; 2],
        rotation: f32,
        uv_rect: [f32; 4],
        color: [f32; 4],
        atlas_id: u32,
        px_range: f32,
        z_layer: f32,
    ) -> Self {
        Self {
            model_matrix: model(center, half_size(size), rotation),
            uv_min_max: uv_rect,
            color_rgba: color,
            corner_radii: [0.0; 4],
            border_color: [0.0; 4],
            params: [px_range, 0.0, z_layer, 0.0],
            flags: [QUAD_MODE_MSDF, atlas_id, 0, 0],
            clip_rect: [0.0; 4],
        }
    }

    /// Overwrite the draw-order layer. For 9-slice quads the layer lives in
    /// `border_color.x` because `params` already carries the border sizes.
    pub fn with_z_layer(mut self, z_layer: f32) -> Self {
        if self.flags[0] == QUAD_MODE_NINE_SLICE {
            self.border_color[0] = z_layer;
        } else {
            self.params[2] = z_layer;
        }
        self
    }

    /// Mode.
    pub fn mode(&self) -> u32 {
        self.flags[0]
    }

    /// Atlas identifier.
    pub fn atlas_id(&self) -> u32 {
        self.flags[1]
    }

    /// Draw-order layer used by [`crate::QuadBatch`] sorting.
    pub fn z_layer(&self) -> f32 {
        if self.flags[0] == QUAD_MODE_NINE_SLICE {
            self.border_color[0]
        } else {
            self.params[2]
        }
    }

    /// Vertex layout constant.
    pub const VERTEX_LAYOUT: mp_render::VertexBufferLayoutDesc<'static> =
        mp_render::VertexBufferLayoutDesc {
            array_stride: core::mem::size_of::<QuadInstance>() as u64,
            step_mode: mp_render::VertexStepMode::Instance,
            attributes: &[
                mp_render::VertexAttributeDesc {
                    offset: 0,
                    shader_location: 0,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 16,
                    shader_location: 1,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 32,
                    shader_location: 2,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 48,
                    shader_location: 3,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 64,
                    shader_location: 4,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 80,
                    shader_location: 5,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 96,
                    shader_location: 6,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 112,
                    shader_location: 7,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 128,
                    shader_location: 8,
                    format: mp_render::VertexFormat::Float32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 144,
                    shader_location: 9,
                    format: mp_render::VertexFormat::Uint32x4,
                },
                mp_render::VertexAttributeDesc {
                    offset: 160,
                    shader_location: 10,
                    format: mp_render::VertexFormat::Float32x4,
                },
            ],
        };
}

fn half_size(size: [f32; 2]) -> [f32; 2] {
    [size[0].abs() * 0.5, size[1].abs() * 0.5]
}

/// Column-major `T * R * S` using the engine's portable trig basis.
pub(crate) fn model(center: [f32; 2], half_extent: [f32; 2], rotation: f32) -> [f32; 16] {
    let (sin, cos) = mp_core::sin_cos_rad(rotation);
    [
        half_extent[0] * cos,
        half_extent[0] * sin,
        0.0,
        0.0,
        -half_extent[1] * sin,
        half_extent[1] * cos,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        center[0],
        center[1],
        0.0,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_is_176_bytes_and_16_aligned() {
        assert_eq!(core::mem::size_of::<QuadInstance>(), 176);
        assert_eq!(core::mem::align_of::<QuadInstance>(), 16);
    }

    #[test]
    fn vertex_layout_covers_every_byte() {
        let attributes = QuadInstance::VERTEX_LAYOUT.attributes;
        assert_eq!(attributes.len(), 11);
        let mut seen = [false; 176];
        for attribute in attributes {
            let size = match attribute.format {
                mp_render::VertexFormat::Float32x4 | mp_render::VertexFormat::Uint32x4 => 16,
                other => panic!("unexpected format {other:?}"),
            };
            let start = attribute.offset as usize;
            for byte in &mut seen[start..start + size] {
                assert!(!*byte, "attribute overlaps at byte {start}");
                *byte = true;
            }
        }
        assert!(seen.iter().all(|byte| *byte));
    }

    #[test]
    fn clip_rect_sets_flag_and_preserves_screen_space() {
        let mut quad = QuadInstance::circle([0.0, 0.0], 10.0, [1.0; 4]);
        quad.set_screen_space(true);
        quad.set_clip_rect(Some([10.0, 20.0, 30.0, 40.0]));
        assert_ne!(quad.flags[3] & 1, 0);
        assert_ne!(quad.flags[3] & 2, 0);
        assert_eq!(quad.clip_rect, [10.0, 20.0, 30.0, 40.0]);
        quad.set_clip_rect(None);
        assert_eq!(quad.flags[3] & 2, 0);
        assert_ne!(quad.flags[3] & 1, 0);
        assert_eq!(quad.clip_rect, [0.0; 4]);
    }

    #[test]
    fn mode_constants_match_the_shader_contract() {
        assert_eq!(QUAD_MODE_SPRITE, 0);
        assert_eq!(QUAD_MODE_SDF, 1);
        assert_eq!(QUAD_MODE_NINE_SLICE, 2);
        assert_eq!(QUAD_MODE_MSDF, 3);
        assert_eq!(QUAD_FLAG_SDF, QUAD_MODE_SDF);
        assert_eq!(QUAD_FLAG_SPRITE, QUAD_MODE_SPRITE);
        assert_eq!(QUAD_FLAG_MSDF_TEXT, QUAD_MODE_MSDF);
    }

    #[test]
    fn sprite_encodes_atlas_and_uvs() {
        let quad = QuadInstance::sprite(
            [100.0, 200.0],
            [40.0, 20.0],
            0.0,
            [0.0, 0.0, 0.5, 0.5],
            [1.0, 1.0, 1.0, 1.0],
            7,
            3.0,
        );
        assert_eq!(quad.mode(), QUAD_MODE_SPRITE);
        assert_eq!(quad.atlas_id(), 7);
        assert_eq!(quad.uv_min_max, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(quad.z_layer(), 3.0);
    }

    #[test]
    fn nine_slice_keeps_borders_and_layer_separate() {
        let quad = QuadInstance::nine_slice(
            [50.0, 50.0],
            [100.0, 40.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [0.25, 0.25, 0.25, 0.25],
            [8.0, 6.0, 8.0, 6.0],
            [1.0; 4],
            2,
            9.0,
        );
        assert_eq!(quad.mode(), QUAD_MODE_NINE_SLICE);
        assert_eq!(quad.atlas_id(), 2);
        assert_eq!(quad.params, [8.0, 6.0, 8.0, 6.0]);
        assert_eq!(quad.border_color[0], 9.0);
        assert_eq!(quad.z_layer(), 9.0);
    }
}
