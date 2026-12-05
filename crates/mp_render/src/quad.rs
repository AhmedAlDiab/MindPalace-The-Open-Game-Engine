//! One 160-byte instance per quad, GLES3-safe.
//!
//! The batch is uploaded as a **vertex instance buffer** and expanded with
//! `@builtin(vertex_index)` (six vertices per quad). No storage buffers are
//! used, so devices limited to GLES3/WebGL2 can render it.
//!
//! The layout is deliberately 16-byte aligned: every field starts on a `vec4`
//! boundary and the whole struct is a multiple of 16 bytes.

/// Instance mode: signed-distance-field shape.
pub const QUAD_FLAG_SDF: u32 = 1;
/// Instance mode: sprite (M2).
pub const QUAD_FLAG_SPRITE: u32 = 0;
/// Instance mode: MSDF text (M2).
pub const QUAD_FLAG_MSDF_TEXT: u32 = 3;

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct QuadInstance {
    // 0..64 — translate * rotate * scale(half_extent)
    pub model_matrix: [f32; 16],
    // 64..80 — [half_width, half_height, 0, 0] for SDF shapes
    pub uv_min_max: [f32; 4],
    // 80..96 — straight-alpha linear RGBA
    pub color_rgba: [f32; 4],
    // 96..112 — [uniform_radius, 0, 0, 0]
    pub corner_radii: [f32; 4],
    // 112..128 — straight-alpha linear RGBA
    pub border_color: [f32; 4],
    // 128..144 — [border_thickness, aa_px, z_bias, 0]
    pub params: [f32; 4],
    // 144..160 — [mode, tex_idx, blend, 0]
    pub flags: [u32; 4],
}

const _: () = assert!(core::mem::size_of::<QuadInstance>() == 160);
const _: () = assert!(core::mem::align_of::<QuadInstance>() == 16);

impl QuadInstance {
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
        let model = mp_core::Mat4::from_translation(mp_core::Vec3::new(center[0], center[1], 0.0))
            * mp_core::Mat4::from_rotation_z(rotation)
            * mp_core::Mat4::from_scale(mp_core::Vec3::new(half_extent[0], half_extent[1], 1.0));

        Self {
            model_matrix: model.to_cols_array(),
            uv_min_max: [half_extent[0], half_extent[1], 0.0, 0.0],
            color_rgba: fill,
            corner_radii: [radius, 0.0, 0.0, 0.0],
            border_color: border,
            params: [border_width, 1.0, 0.0, 0.0],
            flags: [QUAD_FLAG_SDF, 0, 0, 0],
        }
    }

    /// A circle marker, handy for pointer visualisation in the preview.
    pub fn circle(center: [f32; 2], radius: f32, color: [f32; 4]) -> Self {
        Self::sdf(center, [radius, radius], 0.0, radius, color, color, 0.0)
    }

    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: core::mem::size_of::<QuadInstance>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 32,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 80,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 96,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 112,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 128,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 144,
                shader_location: 9,
                format: wgpu::VertexFormat::Uint32x4,
            },
        ],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_is_160_bytes_and_16_aligned() {
        assert_eq!(core::mem::size_of::<QuadInstance>(), 160);
        assert_eq!(core::mem::align_of::<QuadInstance>(), 16);
    }

    #[test]
    fn vertex_layout_covers_every_byte() {
        let attributes = QuadInstance::LAYOUT.attributes;
        assert_eq!(attributes.len(), 10);
        let mut seen = [false; 160];
        for attribute in attributes {
            let size = match attribute.format {
                wgpu::VertexFormat::Float32x4 | wgpu::VertexFormat::Uint32x4 => 16,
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
}
