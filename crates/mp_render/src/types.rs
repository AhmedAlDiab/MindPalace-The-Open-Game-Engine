//! Backend-agnostic GPU resource, pipeline, and render-pass descriptors.

use std::ops::{BitOr, BitOrAssign};

use mp_core::Color;

use crate::handles::{BindGroupLayoutId, RenderTargetId, RenderTargetRef, TextureId};

/// Subset of texture formats supported across desktop, Android GLES3, and WebGL2/WebGPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextureFormat {
    /// Rgba8 unorm srgb variant.
    Rgba8UnormSrgb,
    /// Bgra8 unorm srgb variant.
    Bgra8UnormSrgb,
    /// Rgba8 unorm variant.
    Rgba8Unorm,
    /// Bgra8 unorm variant.
    Bgra8Unorm,
    /// Rgba16 float variant.
    Rgba16Float,
    /// Rgb10a2 unorm variant.
    Rgb10a2Unorm,
    /// Depth24 plus variant.
    Depth24Plus,
    /// Depth24 plus stencil8 variant.
    Depth24PlusStencil8,
    /// Depth32 float variant.
    Depth32Float,
    /// Bc7 RGBA unorm variant.
    Bc7RgbaUnorm,
    /// Bc7 RGBA unorm srgb variant.
    Bc7RgbaUnormSrgb,
    /// Etc2 rgb8 unorm variant.
    Etc2Rgb8Unorm,
    /// Etc2 rgb8 unorm srgb variant.
    Etc2Rgb8UnormSrgb,
    /// Astc4x4 unorm variant.
    Astc4x4Unorm,
    /// Astc4x4 unorm srgb variant.
    Astc4x4UnormSrgb,
}

impl TextureFormat {
    /// Return `true` if srgb.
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

    /// Return `true` when shaders and clear ops must manually sRGB-encode linear values.
    ///
    /// Non-sRGB 8-bit unorm targets (such as WebGL2 `Rgba8Unorm` or linear `Bgra8Unorm`
    /// swapchains without `SURFACE_VIEW_FORMATS`) store raw bytes directly while the
    /// display compositor interprets them as sRGB.
    pub const fn needs_srgb_encode(self) -> bool {
        matches!(self, Self::Rgba8Unorm | Self::Bgra8Unorm)
    }

    /// Return `true` if compressed.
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

    /// Return `true` if depth stencil.
    pub const fn is_depth_stencil(self) -> bool {
        matches!(
            self,
            Self::Depth24Plus | Self::Depth24PlusStencil8 | Self::Depth32Float
        )
    }

    /// Bytes per pixel for uncompressed color formats readable as packed rows.
    pub const fn bytes_per_pixel(self) -> Option<u32> {
        match self {
            Self::Rgba8UnormSrgb
            | Self::Bgra8UnormSrgb
            | Self::Rgba8Unorm
            | Self::Bgra8Unorm
            | Self::Rgb10a2Unorm => Some(4),
            Self::Rgba16Float => Some(8),
            Self::Depth24Plus
            | Self::Depth24PlusStencil8
            | Self::Depth32Float
            | Self::Bc7RgbaUnorm
            | Self::Bc7RgbaUnormSrgb
            | Self::Etc2Rgb8Unorm
            | Self::Etc2Rgb8UnormSrgb
            | Self::Astc4x4Unorm
            | Self::Astc4x4UnormSrgb => None,
        }
    }
}

/// Bitflag newtype for GPU buffer usage flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BufferUsage(pub u32);

impl BufferUsage {
    /// Vertex constant.
    pub const VERTEX: Self = Self(1 << 0);
    /// Index constant.
    pub const INDEX: Self = Self(1 << 1);
    /// Uniform constant.
    pub const UNIFORM: Self = Self(1 << 2);
    /// Copy dst constant.
    pub const COPY_DST: Self = Self(1 << 3);
    /// Copy source constant.
    pub const COPY_SRC: Self = Self(1 << 4);
    /// Map read constant.
    pub const MAP_READ: Self = Self(1 << 5);

    /// Contains.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Union.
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
    /// Texture binding constant.
    pub const TEXTURE_BINDING: Self = Self(1 << 0);
    /// Render attachment constant.
    pub const RENDER_ATTACHMENT: Self = Self(1 << 1);
    /// Copy dst constant.
    pub const COPY_DST: Self = Self(1 << 2);
    /// Copy source constant.
    pub const COPY_SRC: Self = Self(1 << 3);

    /// Contains.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Union.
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
    /// Vertex constant.
    pub const VERTEX: Self = Self(1 << 0);
    /// Fragment constant.
    pub const FRAGMENT: Self = Self(1 << 1);
    /// Vertex fragment constant.
    pub const VERTEX_FRAGMENT: Self = Self(Self::VERTEX.0 | Self::FRAGMENT.0);

    /// Contains.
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
    /// Empty constant.
    pub const EMPTY: Self = Self(0);
    /// Red channel write bit.
    pub const RED: Self = Self(1 << 0);
    /// Green channel write bit.
    pub const GREEN: Self = Self(1 << 1);
    /// Blue channel write bit.
    pub const BLUE: Self = Self(1 << 2);
    /// Alpha channel write bit.
    pub const ALPHA: Self = Self(1 << 3);
    /// All constant.
    pub const ALL: Self = Self(0x0F);

    /// Contains.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Union.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for ColorWriteMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for ColorWriteMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Key hardware limits exposed by a GPU backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendLimits {
    /// Maximum texture dimension 2d.
    pub max_texture_dimension_2d: u32,
    /// Maximum buffer size.
    pub max_buffer_size: u64,
    /// Minimum uniform buffer offset alignment.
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
    /// Whether render attachment is enabled.
    pub render_attachment: bool,
    /// Whether texture binding is enabled.
    pub texture_binding: bool,
    /// Whether filterable is enabled.
    pub filterable: bool,
    /// Whether blendable is enabled.
    pub blendable: bool,
    /// Whether sample count 1 is enabled.
    pub sample_count_1: bool,
    /// Whether sample count 4 is enabled.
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
    /// Label.
    pub label: &'a str,
    /// Size.
    pub size: u64,
    /// Usage.
    pub usage: BufferUsage,
}

/// 2D texture creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct TextureDesc<'a> {
    /// Label.
    pub label: &'a str,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Format.
    pub format: TextureFormat,
    /// Usage.
    pub usage: TextureUsage,
    /// Sample count.
    pub sample_count: u32,
}

/// UV addressing mode for samplers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AddressMode {
    #[default]
    /// Clamp to edge variant.
    ClampToEdge,
    /// Repeat variant.
    Repeat,
}

/// Texel filter mode for samplers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterMode {
    /// Nearest variant.
    Nearest,
    #[default]
    /// Linear variant.
    Linear,
}

/// Sampler creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct SamplerDesc<'a> {
    /// Label.
    pub label: &'a str,
    /// Address u.
    pub address_u: AddressMode,
    /// Address v.
    pub address_v: AddressMode,
    /// Mag filter.
    pub mag_filter: FilterMode,
    /// Minimum filter.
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
/// Vertex format enumeration.
pub enum VertexFormat {
    /// Float32x2 variant.
    Float32x2,
    /// Float32x3 variant.
    Float32x3,
    /// Float32x4 variant.
    Float32x4,
    /// Uint32x4 variant.
    Uint32x4,
    /// Unorm8x4 variant.
    Unorm8x4,
}

impl VertexFormat {
    /// Byte size.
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
/// Vertex step mode enumeration.
pub enum VertexStepMode {
    /// Vertex variant.
    Vertex,
    /// Instance variant.
    Instance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Vertex attribute descriptor.
pub struct VertexAttributeDesc {
    /// Offset.
    pub offset: u64,
    /// Shader location.
    pub shader_location: u32,
    /// Format.
    pub format: VertexFormat,
}

#[derive(Clone, Copy, Debug)]
/// Vertex buffer layout descriptor.
pub struct VertexBufferLayoutDesc<'a> {
    /// Array stride.
    pub array_stride: u64,
    /// Step mode.
    pub step_mode: VertexStepMode,
    /// Attributes.
    pub attributes: &'a [VertexAttributeDesc],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Binding type enumeration.
pub enum BindingType {
    /// Uniform buffer variant.
    UniformBuffer {
        /// Has dynamic offset.
        has_dynamic_offset: bool,
        /// Minimum binding size.
        min_binding_size: u64,
    },
    /// Texture2 d variant.
    Texture2D {
        /// Whether filterable is enabled.
        filterable: bool,
    },
    /// Sampler filtering variant.
    SamplerFiltering,
    /// Texture depth2 d variant.
    TextureDepth2D,
    /// Sampler comparison variant.
    SamplerComparison,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Bind group layout entry descriptor.
pub struct BindGroupLayoutEntryDesc {
    /// Binding.
    pub binding: u32,
    /// Visibility.
    pub visibility: ShaderStage,
    /// Type.
    pub ty: BindingType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Bind group entry descriptor enumeration.
pub enum BindGroupEntryDesc {
    /// Buffer variant.
    Buffer {
        /// Binding.
        binding: u32,
        /// Buffer.
        buffer: crate::handles::BufferId,
        /// Offset.
        offset: u64,
        /// Size.
        size: u64,
    },
    /// Texture variant.
    Texture {
        /// Binding.
        binding: u32,
        /// Texture.
        texture: crate::handles::TextureId,
    },
    /// Sampler variant.
    Sampler {
        /// Binding.
        binding: u32,
        /// Sampler.
        sampler: crate::handles::SamplerId,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// Blend mode descriptor enumeration.
pub enum BlendModeDesc {
    #[default]
    /// Alpha variant.
    Alpha,
    /// Additive variant.
    Additive,
    /// Multiply variant.
    Multiply,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
/// Cull mode enumeration.
pub enum CullMode {
    #[default]
    /// None variant.
    None,
    /// Back variant.
    Back,
    /// Front variant.
    Front,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Compare func enumeration.
pub enum CompareFunc {
    /// Always variant.
    Always,
    /// Less variant.
    Less,
    /// Less equal variant.
    LessEqual,
    /// Greater variant.
    Greater,
    /// Greater equal variant.
    GreaterEqual,
    /// Equal variant.
    Equal,
    /// Not equal variant.
    NotEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Stencil op enumeration.
pub enum StencilOp {
    /// Keep variant.
    Keep,
    /// Replace variant.
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Stencil face descriptor.
pub struct StencilFaceDesc {
    /// Compare.
    pub compare: CompareFunc,
    /// Fail op.
    pub fail_op: StencilOp,
    /// Depth fail op.
    pub depth_fail_op: StencilOp,
    /// Pass op.
    pub pass_op: StencilOp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Stencil state descriptor.
pub struct StencilStateDesc {
    /// Front.
    pub front: StencilFaceDesc,
    /// Back.
    pub back: StencilFaceDesc,
    /// Read mask.
    pub read_mask: u32,
    /// Write mask.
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
    /// Constant depth bias factor.
    pub constant: i32,
    /// Slope scale.
    pub slope_scale: f32,
    /// Clamp.
    pub clamp: f32,
}

impl DepthBiasDesc {
    /// None constant.
    pub const NONE: Self = Self {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Depth stencil descriptor.
pub struct DepthStencilDesc {
    /// Format.
    pub format: TextureFormat,
    /// Whether depth write enabled is enabled.
    pub depth_write_enabled: bool,
    /// Depth compare.
    pub depth_compare: CompareFunc,
    /// Stencil.
    pub stencil: StencilStateDesc,
    /// Bias.
    pub bias: DepthBiasDesc,
}

/// Graphics pipeline creation descriptor.
#[derive(Clone, Copy, Debug)]
pub struct PipelineDesc<'a> {
    /// Label.
    pub label: &'a str,
    /// WGSL.
    pub wgsl: &'a str,
    /// Vertex entry.
    pub vertex_entry: &'a str,
    /// `None` for depth-only pipelines (e.g. shadow-map passes).
    pub fragment_entry: Option<&'a str>,
    /// Bind group layouts.
    pub bind_group_layouts: &'a [BindGroupLayoutId],
    /// Vertex buffers.
    pub vertex_buffers: &'a [VertexBufferLayoutDesc<'a>],
    /// `None` for depth-only pipelines (requires `depth_stencil.is_some()`).
    pub color_format: Option<TextureFormat>,
    /// Blend.
    pub blend: Option<BlendModeDesc>,
    /// Color write mask.
    pub color_write_mask: ColorWriteMask,
    /// Cull mode.
    pub cull_mode: CullMode,
    /// Depth stencil.
    pub depth_stencil: Option<DepthStencilDesc>,
    /// Sample count.
    pub sample_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Index format enumeration.
pub enum IndexFormat {
    /// Uint16 variant.
    Uint16,
    /// Uint32 variant.
    Uint32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Viewport.
pub struct Viewport {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
    /// Minimum depth.
    pub min_depth: f32,
    /// Maximum depth.
    pub max_depth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Scissor.
pub struct Scissor {
    /// X component.
    pub x: u32,
    /// Y component.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Load op enumeration.
pub enum LoadOp<T> {
    /// Load variant.
    Load,
    /// Clear variant.
    Clear(T),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Store op enumeration.
pub enum StoreOp {
    /// Store variant.
    Store,
    /// Discard variant.
    Discard,
}

/// Descriptor for creating an offscreen render target.
#[derive(Clone, Copy, Debug)]
pub struct RenderTargetDesc<'a> {
    /// Label.
    pub label: &'a str,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Color format.
    pub color_format: TextureFormat,
    /// Depth format.
    pub depth_format: Option<TextureFormat>,
    /// Sample count.
    pub sample_count: u32,
    /// Whether readable by shader is enabled.
    pub readable_by_shader: bool,
    /// Whether copy source is enabled.
    pub copy_src: bool,
}

/// Metadata for a live offscreen render target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTargetInfo {
    /// Identifier.
    pub id: RenderTargetId,
    /// Color texture.
    pub color_texture: TextureId,
    /// Depth texture.
    pub depth_texture: Option<TextureId>,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Color format.
    pub color_format: TextureFormat,
    /// Depth format.
    pub depth_format: Option<TextureFormat>,
    /// Sample count.
    pub sample_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Color attachment descriptor.
pub struct ColorAttachmentDesc {
    /// Target.
    pub target: RenderTargetRef,
    /// Resolve target.
    pub resolve_target: Option<RenderTargetRef>,
    /// Load.
    pub load: LoadOp<Color>,
    /// Store.
    pub store: StoreOp,
}

impl ColorAttachmentDesc {
    /// Load.
    pub const fn load(target: RenderTargetRef) -> Self {
        Self {
            target,
            resolve_target: None,
            load: LoadOp::Load,
            store: StoreOp::Store,
        }
    }

    /// Clear all stored entries.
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
/// Depth stencil attachment descriptor.
pub struct DepthStencilAttachmentDesc {
    /// Texture.
    pub texture: TextureId,
    /// Depth load.
    pub depth_load: Option<LoadOp<f32>>,
    /// Depth store.
    pub depth_store: Option<StoreOp>,
    /// Stencil load.
    pub stencil_load: Option<LoadOp<u32>>,
    /// Stencil store.
    pub stencil_store: Option<StoreOp>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Render pass descriptor.
pub struct RenderPassDesc {
    /// Label.
    pub label: &'static str,
    /// `None` for depth-only render passes (e.g. shadow-map passes).
    pub color: Option<ColorAttachmentDesc>,
    /// Depth stencil.
    pub depth_stencil: Option<DepthStencilAttachmentDesc>,
}

/// Backend-agnostic adapter metadata for CLI diagnostics and `mp doctor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterInfo {
    /// Name.
    pub name: String,
    /// Backend.
    pub backend: String,
    /// Device type.
    pub device_type: String,
    /// Driver.
    pub driver: String,
    /// Driver info.
    pub driver_info: String,
    /// Vendor.
    pub vendor: u32,
    /// Device.
    pub device: u32,
}
