//! Data-driven 3D material descriptors, pass kinds, vertex layout declarations,
//! and per-instance GPU data (zero pipelines created per material instance).

use bytemuck::{Pod, Zeroable};
use mp_render::{
    BindGroupId, BufferId, SamplerId, TextureId, VertexAttributeDesc, VertexBufferLayoutDesc,
    VertexFormat, VertexStepMode,
};

use crate::mesh::Vertex3D;

/// Explicit 3D render pass ordering bucket.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PassKind3D {
    /// Depth write ON, alpha blend OFF, grouped & sorted front-to-back.
    #[default]
    Opaque = 0,
    /// Depth write ON, alpha blend OFF, fragment discard below `alpha_cutoff`.
    AlphaMask = 1,
    /// Depth write OFF, source-alpha blend ON, sorted strictly back-to-front.
    Transparent = 2,
}

impl PassKind3D {
    /// Index.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// All.
    pub const fn all() -> [Self; 3] {
        [Self::Opaque, Self::AlphaMask, Self::Transparent]
    }
}

/// Handle to a material stored in [`crate::Renderer3D`]'s material table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MaterialId(pub u32);

/// Data-driven material descriptor declared outside WGSL shaders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialDesc3D {
    /// Base color.
    pub base_color: [f32; 4],
    /// Specular exponent.
    pub specular_exponent: f32,
    /// Specular strength.
    pub specular_strength: f32,
    /// Alpha cutoff.
    pub alpha_cutoff: f32,
    /// Pass.
    pub pass: PassKind3D,
    /// Whether double sided is enabled.
    pub double_sided: bool,
    /// Whether cast shadows is enabled.
    pub cast_shadows: bool,
    /// Whether receive shadows is enabled.
    pub receive_shadows: bool,
    /// Base color texture.
    pub base_color_texture: Option<(TextureId, SamplerId)>,
}

impl Default for MaterialDesc3D {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            specular_exponent: 32.0,
            specular_strength: 0.5,
            alpha_cutoff: 0.5,
            pass: PassKind3D::Opaque,
            double_sided: false,
            cast_shadows: true,
            receive_shadows: true,
            base_color_texture: None,
        }
    }
}

/// Per-material GPU uniform (`@group(2) @binding(0)`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MaterialUniform {
    /// Base color.
    pub base_color: [f32; 4],
    /// `x` = specular_exponent, `y` = specular_strength, `z` = alpha_cutoff
    /// (`0.0` disables discard), `w` = receive_shadows (`1.0` or `0.0`).
    pub params: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<MaterialUniform>() == 32);
const _: () = assert!(core::mem::align_of::<MaterialUniform>() == 16);

impl MaterialUniform {
    /// Construct from descriptor.
    pub fn from_desc(desc: &MaterialDesc3D) -> Self {
        let cutoff = if matches!(desc.pass, PassKind3D::AlphaMask) {
            desc.alpha_cutoff.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            base_color: desc.base_color,
            params: [
                desc.specular_exponent,
                desc.specular_strength,
                cutoff,
                if desc.receive_shadows { 1.0 } else { 0.0 },
            ],
        }
    }
}

/// Live material record owned by [`crate::Renderer3D`].
pub struct Material3D {
    /// Descriptor.
    pub desc: MaterialDesc3D,
    /// Uniform.
    pub uniform: MaterialUniform,
    pub(crate) uniform_buffer: BufferId,
    pub(crate) bind_group: BindGroupId,
}

/// Per-instance vertex attribute payload (slot 1, `VertexStepMode::Instance`, 80 B).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct InstanceData3D {
    /// Column-major 4×4 model matrix (`@location(4..=7)`).
    pub model: [[f32; 4]; 4],
    /// Per-instance RGBA tint (`@location(8)`).
    pub base_color: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<InstanceData3D>() == 80);

impl InstanceData3D {
    /// Create a new instance.
    pub const fn new(model: [[f32; 4]; 4], base_color: [f32; 4]) -> Self {
        Self { model, base_color }
    }

    const ATTRIBUTES: [VertexAttributeDesc; 5] = [
        VertexAttributeDesc {
            format: VertexFormat::Float32x4,
            offset: 0,
            shader_location: 4,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x4,
            offset: 16,
            shader_location: 5,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x4,
            offset: 32,
            shader_location: 6,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x4,
            offset: 48,
            shader_location: 7,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x4,
            offset: 64,
            shader_location: 8,
        },
    ];

    /// Vertex layout constant.
    pub const VERTEX_LAYOUT: VertexBufferLayoutDesc<'static> = VertexBufferLayoutDesc {
        array_stride: 80,
        step_mode: VertexStepMode::Instance,
        attributes: &Self::ATTRIBUTES,
    };
}

/// Data-declared vertex attribute semantic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexSemantic3D {
    /// Position variant.
    Position,
    /// Normal variant.
    Normal,
    /// UV variant.
    Uv,
    /// Color variant.
    Color,
    /// Instance model variant.
    InstanceModel,
    /// Instance color variant.
    InstanceColor,
}

/// Data-driven mesh vertex layout declared outside WGSL shaders.
#[derive(Clone, Copy, Debug)]
pub struct MeshLayout3D {
    /// Label.
    pub label: &'static str,
    /// Buffers.
    pub buffers: &'static [VertexBufferLayoutDesc<'static>],
    /// Semantics.
    pub semantics: &'static [VertexSemantic3D],
}

impl MeshLayout3D {
    const STD_BUFFERS: [VertexBufferLayoutDesc<'static>; 1] = [Vertex3D::VERTEX_LAYOUT];
    const INST_BUFFERS: [VertexBufferLayoutDesc<'static>; 2] =
        [Vertex3D::VERTEX_LAYOUT, InstanceData3D::VERTEX_LAYOUT];
    const STD_SEMANTICS: [VertexSemantic3D; 4] = [
        VertexSemantic3D::Position,
        VertexSemantic3D::Normal,
        VertexSemantic3D::Uv,
        VertexSemantic3D::Color,
    ];
    const INST_SEMANTICS: [VertexSemantic3D; 6] = [
        VertexSemantic3D::Position,
        VertexSemantic3D::Normal,
        VertexSemantic3D::Uv,
        VertexSemantic3D::Color,
        VertexSemantic3D::InstanceModel,
        VertexSemantic3D::InstanceColor,
    ];

    /// Single-draw mesh layout (slot 0: `Vertex3D`).
    pub const STANDARD: Self = Self {
        label: "mp-3d-standard-layout",
        buffers: &Self::STD_BUFFERS,
        semantics: &Self::STD_SEMANTICS,
    };

    /// Instanced mesh layout (slot 0: `Vertex3D`, slot 1: `InstanceData3D`).
    pub const INSTANCED: Self = Self {
        label: "mp-3d-instanced-layout",
        buffers: &Self::INST_BUFFERS,
        semantics: &Self::INST_SEMANTICS,
    };
}

/// Compact key identifying a compiled 3D graphics pipeline variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub pass: PassKind3D,
    pub instanced: bool,
    pub double_sided: bool,
}

impl PipelineKey {
    pub const COUNT: usize = 12;

    pub const fn index(self) -> usize {
        (self.pass.index() * 4)
            + (if self.instanced { 2 } else { 0 })
            + (if self.double_sided { 1 } else { 0 })
    }
}
