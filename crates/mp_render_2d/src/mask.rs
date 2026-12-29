//! GLES3-safe `Depth24PlusStencil8` stencil clip masks for 2D rendering.

use mp_render::{
    CompareFunc, DepthStencilDesc, GpuBackend, StencilFaceDesc, StencilOp, StencilStateDesc,
    TextureDesc, TextureFormat, TextureId, TextureUsage,
};

/// Stencil format universally supported on Android GLES3, WebGL2 downlevel, and desktop.
pub const STENCIL_FORMAT: TextureFormat = TextureFormat::Depth24PlusStencil8;

/// Stencil test/write mode for masked 2D draw passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskMode {
    #[default]
    /// None variant.
    None,
    /// Write mask variant.
    WriteMask,
    /// Draw inside mask variant.
    DrawInsideMask,
    /// Draw outside mask variant.
    DrawOutsideMask,
}

impl MaskMode {
    /// All constant.
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::WriteMask,
        Self::DrawInsideMask,
        Self::DrawOutsideMask,
    ];

    /// Index.
    pub const fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::WriteMask => 1,
            Self::DrawInsideMask => 2,
            Self::DrawOutsideMask => 3,
        }
    }

    /// Depth stencil descriptor.
    pub const fn depth_stencil_desc(self) -> Option<DepthStencilDesc> {
        let (compare, pass_op) = match self {
            Self::None => return None,
            Self::WriteMask => (CompareFunc::Always, StencilOp::Replace),
            Self::DrawInsideMask => (CompareFunc::Equal, StencilOp::Keep),
            Self::DrawOutsideMask => (CompareFunc::NotEqual, StencilOp::Keep),
        };
        let face = StencilFaceDesc {
            compare,
            fail_op: StencilOp::Keep,
            depth_fail_op: StencilOp::Keep,
            pass_op,
        };
        Some(DepthStencilDesc {
            format: STENCIL_FORMAT,
            depth_write_enabled: false,
            depth_compare: CompareFunc::Always,
            stencil: StencilStateDesc {
                front: face,
                back: face,
                read_mask: 0xFF,
                write_mask: if matches!(self, Self::WriteMask) {
                    0xFF
                } else {
                    0x00
                },
            },
            bias: mp_render::DepthBiasDesc::NONE,
        })
    }
}

/// Reusable `Depth24PlusStencil8` attachment resized lazily on target change.
pub struct StencilMaskTarget {
    texture: TextureId,
    width: u32,
    height: u32,
}

impl StencilMaskTarget {
    /// Create a new instance.
    pub fn new(backend: &mut impl GpuBackend, width: u32, height: u32) -> Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        let texture = create_stencil_tex(backend, width, height)?;
        Ok(Self {
            texture,
            width,
            height,
        })
    }

    /// Resize the stencil texture only if dimensions changed.
    pub fn ensure(
        &mut self,
        backend: &mut impl GpuBackend,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return Ok(());
        }
        let next = create_stencil_tex(backend, width, height)?;
        backend.destroy_texture(self.texture);
        self.texture = next;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Texture identifier.
    pub fn texture_id(&self) -> TextureId {
        self.texture
    }

    /// Size.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut impl GpuBackend) {
        backend.destroy_texture(self.texture);
    }
}

fn create_stencil_tex(
    backend: &mut impl GpuBackend,
    width: u32,
    height: u32,
) -> Result<TextureId, String> {
    backend
        .create_texture(&TextureDesc {
            label: "mp-stencil-mask",
            width,
            height,
            format: STENCIL_FORMAT,
            usage: TextureUsage::RENDER_ATTACHMENT,
            sample_count: 1,
        })
        .map_err(|e| e.to_string())
}
