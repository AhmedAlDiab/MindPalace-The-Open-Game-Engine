//! Per-batch GLES3-safe 2D blend modes (`Alpha`, `Additive`, `Multiply`).

/// Blend mode encoded in `QuadInstance::flags[3]` bits `2..4` or passed to
/// [`crate::PolygonPipeline`].
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendMode2D {
    #[default]
    Alpha = 0,
    Additive = 1,
    Multiply = 2,
}

impl BlendMode2D {
    pub const ALL: [Self; 3] = [Self::Alpha, Self::Additive, Self::Multiply];

    pub const fn from_bits(bits: u32) -> Self {
        match bits & 0x3 {
            1 => Self::Additive,
            2 => Self::Multiply,
            _ => Self::Alpha,
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn wgpu_blend_state(self) -> wgpu::BlendState {
        match self {
            Self::Alpha => wgpu::BlendState::ALPHA_BLENDING,
            Self::Additive => wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
            },
            Self::Multiply => wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Dst,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
            },
        }
    }
}
