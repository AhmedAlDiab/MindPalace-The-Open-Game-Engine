//! Backend-agnostic GPU resource, pipeline, and render-pass descriptors.

use std::ops::{BitOr, BitOrAssign};

use mp_core::Color;

use crate::handles::{BindGroupLayoutId, RenderTargetId, RenderTargetRef, TextureId};

/// Subset of texture formats supported across desktop, Android GLES3, and WebGL2/WebGPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextureFormat {
    Rgba8UnormSrgb,
    Bgra8UnormSrgb,
    Rgba8Unorm,
    Bgra8Unorm,
    Rgba16Float,
    Rgb10a2Unorm,
    Depth24Plus,
    Depth24PlusStencil8,
    Depth32Float,
    Bc7RgbaUnorm,
    Bc7RgbaUnormSrgb,
    Etc2Rgb8Unorm,
    Etc2Rgb8UnormSrgb,
    Astc4x4Unorm,
    Astc4x4UnormSrgb,
}

impl TextureFormat {
    pub const fn is_srgb(self) -> bool {
        matches!(
            self,
            Self::Rgba8UnormSrgb
                | Self::Bgra8UnormSrgb
                | Self::Bc7RgbaUnormSrgb
                | Self::Etc2Rgb8UnormSrgb
                | Self::Astc4x4UnormSrgb
        )
    }

    pub const fn is_compressed(self) -> bool {
        matches!(
            self,
            Self::Bc7RgbaUnorm
                | Self::Bc7RgbaUnormSrgb
                | Self::Etc2Rgb8Unorm
                | Self::Etc2Rgb8UnormSrgb
                | Self::Astc4x4Unorm
                | Self::Astc4x4UnormSrgb
        )
    }

    pub const fn is_depth_stencil(self) -> bool {
        matches!(
            self,
            Self::Depth24Plus | Self::Depth24PlusStencil8 | Self::Depth32Float
        )
    }
}

/// Bitflag newtype for GPU buffer usage flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BufferUsage(pub u32);

impl BufferUsage {
    pub const VERTEX: Self = Self(1 << 0);
    pub const INDEX: Self = Self(1 << 1);
    pub const UNIFORM: Self = Self(1 << 2);
    pub const COPY_DST: Self = Self(1 << 3);
    pub const COPY_SRC: Self = Self(1 << 4);
    pub const MAP_READ: Self = Self(1 << 5);

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for BufferUsage {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for BufferUsage {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Bitflag newtype for GPU texture usage flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureUsage(pub u32);

impl TextureUsage {
    pub const TEXTURE_BINDING: Self = Self(1 << 0);
    pub const RENDER_ATTACHMENT: Self = Self(1 << 1);
    pub const COPY_DST: Self = Self(1 << 2);
    pub const COPY_SRC: Self = Self(1 << 3);

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for TextureUsage {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for TextureUsage {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Bitflag newtype for shader stage visibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShaderStage(pub u8);

impl ShaderStage {
    pub const VERTEX: Self = Self(1 << 0);
    pub const FRAGMENT: Self = Self(1 << 1);
    pub const VERTEX_FRAGMENT: Self = Self(Self::VERTEX.0 | Self::FRAGMENT.0);

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl BitOr for ShaderStage {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Color attachment write mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorWriteMask(pub u8);

impl ColorWriteMask {
    pub const EMPTY: Self = Self(0);
    pub const ALL: Self = Self(0x0F);
}

/// Key hardware limits exposed by a GPU backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendLimits {
    pub max_texture_dimension_2d: u32,
    pub max_buffer_size: u64,
    pub min_uniform_buffer_offset_alignment: u32,
}

impl Default for BackendLimits {
    fn default() -> Self {
        Self {
            max_texture_dimension_2d: 4096,
            max_buffer_size: 256 * 1024 * 1024,
            min_uniform_buffer_offset_alignment: 256,
        }
    }
}

/// Texture format capability flags for validation without touching `wgpu`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatFeatures {
    pub render_attachment: bool,
    pub texture_binding: bool,
    pub filterable: bool,
    pub blendable: bool,
    pub sample_count_1: bool,
    pub sample_count_4: bool,
}

impl Default for FormatFeatures {
    fn default() -> Self {
        Self {
            render_attachment: true,
            texture_binding: true,
            filterable: true,
            blendable: true,
            sample_count_1: true,
            sample_count_4: true,
        }
    }
}

/// Buffer creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct BufferDesc<'a> {
    pub label: &'a str,
    pub size: u64,
    pub usage: BufferUsage,
}

/// 2D texture creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct TextureDesc<'a> {
    pub label: &'a str,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub usage: TextureUsage,
    pub sample_count: u32,
}

/// UV addressing mode for samplers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AddressMode {
    #[default]
    ClampToEdge,
    Repeat,
}

/// Texel filter mode for samplers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterMode {
    Nearest,
    #[default]
    Linear,
}

/// Sampler creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct SamplerDesc<'a> {
    pub label: &'a str,
    pub address_u: AddressMode,
    pub address_v: AddressMode,
    pub mag_filter: FilterMode,
    pub min_filter: FilterMode,
    /// Optional depth-comparison function for shadow-map hardware PCF sampling.
    pub compare: Option<CompareFunc>,
}

impl Default for SamplerDesc<'_> {
    fn default() -> Self {
        Self {
            label: "mp-sampler",
            address_u: AddressMode::ClampToEdge,
            address_v: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            compare: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexFormat {
    Float32x2,
    Float32x3,
    Float32x4,
    Uint32x4,
    Unorm8x4,
}

impl VertexFormat {
    pub const fn byte_size(self) -> u64 {
        match self {
            Self::Float32x2 => 8,
            Self::Float32x3 => 12,
            Self::Float32x4 | Self::Uint32x4 => 16,
            Self::Unorm8x4 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexStepMode {
    Vertex,
    Instance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexAttributeDesc {
    pub offset: u64,
    pub shader_location: u32,
    pub format: VertexFormat,
}

#[derive(Clone, Copy, Debug)]
pub struct VertexBufferLayoutDesc<'a> {
    pub array_stride: u64,
    pub step_mode: VertexStepMode,
    pub attributes: &'a [VertexAttributeDesc],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingType {
    UniformBuffer {
        has_dynamic_offset: bool,
        min_binding_size: u64,
    },
    Texture2D {
        filterable: bool,
    },
    SamplerFiltering,
    TextureDepth2D,
    SamplerComparison,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindGroupLayoutEntryDesc {
    pub binding: u32,
    pub visibility: ShaderStage,
    pub ty: BindingType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindGroupEntryDesc {
    Buffer {
        binding: u32,
        buffer: crate::handles::BufferId,
        offset: u64,
        size: u64,
    },
    Texture {
        binding: u32,
        texture: crate::handles::TextureId,
    },
    Sampler {
        binding: u32,
        sampler: crate::handles::SamplerId,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendModeDesc {
    #[default]
    Alpha,
    Additive,
    Multiply,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CullMode {
    #[default]
    None,
    Back,
    Front,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompareFunc {
    Always,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StencilOp {
    Keep,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilFaceDesc {
    pub compare: CompareFunc,
    pub fail_op: StencilOp,
    pub depth_fail_op: StencilOp,
    pub pass_op: StencilOp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilStateDesc {
    pub front: StencilFaceDesc,
    pub back: StencilFaceDesc,
    pub read_mask: u32,
    pub write_mask: u32,
}

impl Default for StencilStateDesc {
    fn default() -> Self {
        let face = StencilFaceDesc {
            compare: CompareFunc::Always,
            fail_op: StencilOp::Keep,
            depth_fail_op: StencilOp::Keep,
            pass_op: StencilOp::Keep,
        };
        Self {
            front: face,
            back: face,
            read_mask: 0xFF,
            write_mask: 0xFF,
        }
    }
}

/// Constant and slope-scaled depth bias for shadow-map rasterization.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DepthBiasDesc {
    pub constant: i32,
    pub slope_scale: f32,
    pub clamp: f32,
}

impl DepthBiasDesc {
    pub const NONE: Self = Self {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthStencilDesc {
    pub format: TextureFormat,
    pub depth_write_enabled: bool,
    pub depth_compare: CompareFunc,
    pub stencil: StencilStateDesc,
    pub bias: DepthBiasDesc,
}

/// Graphics pipeline creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct PipelineDesc<'a> {
    pub label: &'a str,
    pub wgsl: &'a str,
    pub vertex_entry: &'a str,
    /// `None` for depth-only pipelines (e.g. shadow-map passes).
    pub fragment_entry: Option<&'a str>,
    pub bind_group_layouts: &'a [BindGroupLayoutId],
    pub vertex_buffers: &'a [VertexBufferLayoutDesc<'a>],
    /// `None` for depth-only pipelines (requires `depth_stencil.is_some()`).
    pub color_format: Option<TextureFormat>,
    pub blend: Option<BlendModeDesc>,
    pub color_write_mask: ColorWriteMask,
    pub cull_mode: CullMode,
    pub depth_stencil: Option<DepthStencilDesc>,
    pub sample_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IndexFormat {
    Uint16,
    Uint32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scissor {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoadOp<T> {
    Load,
    Clear(T),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp {
    Store,
    Discard,
}

/// Descriptor for creating an offscreen render target.
#[derive(Clone, Copy, Debug)]
pub struct RenderTargetDesc<'a> {
    pub label: &'a str,
    pub width: u32,
    pub height: u32,
    pub color_format: TextureFormat,
    pub depth_format: Option<TextureFormat>,
    pub sample_count: u32,
    pub readable_by_shader: bool,
    pub copy_src: bool,
}

/// Metadata for a live offscreen render target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTargetInfo {
    pub id: RenderTargetId,
    pub color_texture: TextureId,
    pub depth_texture: Option<TextureId>,
    pub width: u32,
    pub height: u32,
    pub color_format: TextureFormat,
    pub depth_format: Option<TextureFormat>,
    pub sample_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorAttachmentDesc {
    pub target: RenderTargetRef,
    pub resolve_target: Option<RenderTargetRef>,
    pub load: LoadOp<Color>,
    pub store: StoreOp,
}

impl ColorAttachmentDesc {
    pub const fn load(target: RenderTargetRef) -> Self {
        Self {
            target,
            resolve_target: None,
            load: LoadOp::Load,
            store: StoreOp::Store,
        }
    }

    pub const fn clear(target: RenderTargetRef, color: Color) -> Self {
        Self {
            target,
            resolve_target: None,
            load: LoadOp::Clear(color),
            store: StoreOp::Store,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthStencilAttachmentDesc {
    pub texture: TextureId,
    pub depth_load: Option<LoadOp<f32>>,
    pub depth_store: Option<StoreOp>,
    pub stencil_load: Option<LoadOp<u32>>,
    pub stencil_store: Option<StoreOp>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderPassDesc {
    pub label: &'static str,
    /// `None` for depth-only render passes (e.g. shadow-map passes).
    pub color: Option<ColorAttachmentDesc>,
    pub depth_stencil: Option<DepthStencilAttachmentDesc>,
}

/// Backend-agnostic adapter metadata for CLI diagnostics and `mp doctor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterInfo {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
    pub vendor: u32,
    pub device: u32,
}
