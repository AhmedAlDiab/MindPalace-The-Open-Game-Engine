//! Per-batch GLES3-safe 2D blend modes (`Alpha`, `Additive`, `Multiply`).

use mp_render::BlendModeDesc;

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

    pub const fn to_blend_desc(self) -> BlendModeDesc {
        match self {
            Self::Alpha => BlendModeDesc::Alpha,
            Self::Additive => BlendModeDesc::Additive,
            Self::Multiply => BlendModeDesc::Multiply,
        }
    }
}
