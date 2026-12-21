//! GLES3-safe `Depth24PlusStencil8` stencil clip masks for 2D rendering.

/// Stencil format universally supported on Android GLES3, WebGL2 downlevel, and desktop.
pub const STENCIL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// Stencil test/write mode for masked 2D draw passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskMode {
    #[default]
    None,
    WriteMask,
    DrawInsideMask,
    DrawOutsideMask,
}

impl MaskMode {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::WriteMask,
        Self::DrawInsideMask,
        Self::DrawOutsideMask,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::WriteMask => 1,
            Self::DrawInsideMask => 2,
            Self::DrawOutsideMask => 3,
        }
    }

    pub fn depth_stencil_state(self) -> Option<wgpu::DepthStencilState> {
        let (compare, pass_op) = match self {
            Self::None => return None,
            Self::WriteMask => (
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::Replace,
            ),
            Self::DrawInsideMask => (wgpu::CompareFunction::Equal, wgpu::StencilOperation::Keep),
            Self::DrawOutsideMask => (
                wgpu::CompareFunction::NotEqual,
                wgpu::StencilOperation::Keep,
            ),
        };
        let face = wgpu::StencilFaceState {
            compare,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op,
        };
        Some(wgpu::DepthStencilState {
            format: STENCIL_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: 0xFF,
                write_mask: if matches!(self, Self::WriteMask) {
                    0xFF
                } else {
                    0x00
                },
            },
            bias: wgpu::DepthBiasState::default(),
        })
    }
}

/// Reusable `Depth24PlusStencil8` attachment resized lazily on target change.
pub struct StencilMaskTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl StencilMaskTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let (texture, view) = create_stencil_tex(device, width, height);
        Self {
            texture,
            view,
            width,
            height,
        }
    }

    /// Resize the stencil texture only if dimensions changed.
    pub fn ensure(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return;
        }
        let (texture, view) = create_stencil_tex(device, width, height);
        self.texture = texture;
        self.view = view;
        self.width = width;
        self.height = height;
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }
}

fn create_stencil_tex(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mp-stencil-mask"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: STENCIL_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}
