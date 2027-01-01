//! Pure conversions between `mp_render` backend-agnostic descriptors and `wgpu`.

use mp_core::Color;

use crate::types::{
    AddressMode, BlendModeDesc, BufferUsage, ColorWriteMask, CompareFunc, CullMode,
    DepthStencilDesc, FilterMode, FormatFeatures, IndexFormat, LoadOp, ShaderStage,
    StencilFaceDesc, StencilOp, StoreOp, TextureFormat, TextureUsage, VertexFormat, VertexStepMode,
};

pub(crate) fn to_wgpu_format(format: TextureFormat) -> wgpu::TextureFormat {
    match format {
        TextureFormat::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Bgra8UnormSrgb => wgpu::TextureFormat::Bgra8UnormSrgb,
        TextureFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8Unorm => wgpu::TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
        TextureFormat::Rgb10a2Unorm => wgpu::TextureFormat::Rgb10a2Unorm,
        TextureFormat::Depth24Plus => wgpu::TextureFormat::Depth24Plus,
        TextureFormat::Depth24PlusStencil8 => wgpu::TextureFormat::Depth24PlusStencil8,
        TextureFormat::Depth32Float => wgpu::TextureFormat::Depth32Float,
        TextureFormat::Bc7RgbaUnorm => wgpu::TextureFormat::Bc7RgbaUnorm,
        TextureFormat::Bc7RgbaUnormSrgb => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        TextureFormat::Etc2Rgb8Unorm => wgpu::TextureFormat::Etc2Rgb8Unorm,
        TextureFormat::Etc2Rgb8UnormSrgb => wgpu::TextureFormat::Etc2Rgb8UnormSrgb,
        TextureFormat::Astc4x4Unorm => wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        },
        TextureFormat::Astc4x4UnormSrgb => wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        },
    }
}

pub(crate) fn try_from_wgpu_format(format: wgpu::TextureFormat) -> Option<TextureFormat> {
    match format {
        wgpu::TextureFormat::Rgba8UnormSrgb => Some(TextureFormat::Rgba8UnormSrgb),
        wgpu::TextureFormat::Bgra8UnormSrgb => Some(TextureFormat::Bgra8UnormSrgb),
        wgpu::TextureFormat::Rgba8Unorm => Some(TextureFormat::Rgba8Unorm),
        wgpu::TextureFormat::Bgra8Unorm => Some(TextureFormat::Bgra8Unorm),
        wgpu::TextureFormat::Rgba16Float => Some(TextureFormat::Rgba16Float),
        wgpu::TextureFormat::Rgb10a2Unorm => Some(TextureFormat::Rgb10a2Unorm),
        wgpu::TextureFormat::Depth24Plus => Some(TextureFormat::Depth24Plus),
        wgpu::TextureFormat::Depth24PlusStencil8 => Some(TextureFormat::Depth24PlusStencil8),
        wgpu::TextureFormat::Depth32Float => Some(TextureFormat::Depth32Float),
        wgpu::TextureFormat::Bc7RgbaUnorm => Some(TextureFormat::Bc7RgbaUnorm),
        wgpu::TextureFormat::Bc7RgbaUnormSrgb => Some(TextureFormat::Bc7RgbaUnormSrgb),
        wgpu::TextureFormat::Etc2Rgb8Unorm => Some(TextureFormat::Etc2Rgb8Unorm),
        wgpu::TextureFormat::Etc2Rgb8UnormSrgb => Some(TextureFormat::Etc2Rgb8UnormSrgb),
        wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        } => Some(TextureFormat::Astc4x4Unorm),
        wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        } => Some(TextureFormat::Astc4x4UnormSrgb),
        _ => None,
    }
}

pub(crate) fn from_wgpu_format(format: wgpu::TextureFormat) -> TextureFormat {
    try_from_wgpu_format(format).unwrap_or(TextureFormat::Rgba8UnormSrgb)
}

pub(crate) fn from_wgpu_format_features(features: wgpu::TextureFormatFeatures) -> FormatFeatures {
    FormatFeatures {
        render_attachment: features
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT),
        texture_binding: features
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING),
        filterable: features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE),
        blendable: features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE),
        sample_count_1: features.flags.sample_count_supported(1),
        sample_count_4: features.flags.sample_count_supported(4),
    }
}

pub(crate) fn to_wgpu_buffer_usage(usage: BufferUsage) -> wgpu::BufferUsages {
    let mut out = wgpu::BufferUsages::empty();
    for (s, d) in [
        (BufferUsage::VERTEX, wgpu::BufferUsages::VERTEX),
        (BufferUsage::INDEX, wgpu::BufferUsages::INDEX),
        (BufferUsage::UNIFORM, wgpu::BufferUsages::UNIFORM),
        (BufferUsage::COPY_DST, wgpu::BufferUsages::COPY_DST),
        (BufferUsage::COPY_SRC, wgpu::BufferUsages::COPY_SRC),
        (BufferUsage::MAP_READ, wgpu::BufferUsages::MAP_READ),
    ] {
        if usage.contains(s) {
            out |= d;
        }
    }
    out
}

pub(crate) fn to_wgpu_texture_usage(usage: TextureUsage) -> wgpu::TextureUsages {
    let mut out = wgpu::TextureUsages::empty();
    for (s, d) in [
        (
            TextureUsage::TEXTURE_BINDING,
            wgpu::TextureUsages::TEXTURE_BINDING,
        ),
        (
            TextureUsage::RENDER_ATTACHMENT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        ),
        (TextureUsage::COPY_DST, wgpu::TextureUsages::COPY_DST),
        (TextureUsage::COPY_SRC, wgpu::TextureUsages::COPY_SRC),
    ] {
        if usage.contains(s) {
            out |= d;
        }
    }
    out
}

pub(crate) fn to_wgpu_shader_stages(stage: ShaderStage) -> wgpu::ShaderStages {
    let mut out = wgpu::ShaderStages::empty();
    if stage.contains(ShaderStage::VERTEX) {
        out |= wgpu::ShaderStages::VERTEX;
    }
    if stage.contains(ShaderStage::FRAGMENT) {
        out |= wgpu::ShaderStages::FRAGMENT;
    }
    out
}

pub(crate) fn to_wgpu_address_mode(mode: AddressMode) -> wgpu::AddressMode {
    match mode {
        AddressMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        AddressMode::Repeat => wgpu::AddressMode::Repeat,
    }
}

pub(crate) fn to_wgpu_filter_mode(mode: FilterMode) -> wgpu::FilterMode {
    match mode {
        FilterMode::Nearest => wgpu::FilterMode::Nearest,
        FilterMode::Linear => wgpu::FilterMode::Linear,
    }
}

pub(crate) fn to_wgpu_vertex_format(format: VertexFormat) -> wgpu::VertexFormat {
    match format {
        VertexFormat::Float32x2 => wgpu::VertexFormat::Float32x2,
        VertexFormat::Float32x3 => wgpu::VertexFormat::Float32x3,
        VertexFormat::Float32x4 => wgpu::VertexFormat::Float32x4,
        VertexFormat::Uint32x4 => wgpu::VertexFormat::Uint32x4,
        VertexFormat::Unorm8x4 => wgpu::VertexFormat::Unorm8x4,
    }
}

pub(crate) fn to_wgpu_step_mode(mode: VertexStepMode) -> wgpu::VertexStepMode {
    match mode {
        VertexStepMode::Vertex => wgpu::VertexStepMode::Vertex,
        VertexStepMode::Instance => wgpu::VertexStepMode::Instance,
    }
}

pub(crate) fn to_wgpu_blend(mode: BlendModeDesc) -> wgpu::BlendState {
    match mode {
        BlendModeDesc::Alpha => wgpu::BlendState::ALPHA_BLENDING,
        BlendModeDesc::Additive => wgpu::BlendState {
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
        BlendModeDesc::Multiply => wgpu::BlendState {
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

pub(crate) fn to_wgpu_color_writes(mask: ColorWriteMask) -> wgpu::ColorWrites {
    const MAP: [(ColorWriteMask, wgpu::ColorWrites); 4] = [
        (ColorWriteMask::RED, wgpu::ColorWrites::RED),
        (ColorWriteMask::GREEN, wgpu::ColorWrites::GREEN),
        (ColorWriteMask::BLUE, wgpu::ColorWrites::BLUE),
        (ColorWriteMask::ALPHA, wgpu::ColorWrites::ALPHA),
    ];
    MAP.into_iter()
        .fold(wgpu::ColorWrites::empty(), |acc, (s, d)| {
            if mask.contains(s) { acc | d } else { acc }
        })
}

pub(crate) fn to_wgpu_cull(cull: CullMode) -> Option<wgpu::Face> {
    match cull {
        CullMode::None => None,
        CullMode::Back => Some(wgpu::Face::Back),
        CullMode::Front => Some(wgpu::Face::Front),
    }
}

pub(crate) fn to_wgpu_compare(cmp: CompareFunc) -> wgpu::CompareFunction {
    match cmp {
        CompareFunc::Always => wgpu::CompareFunction::Always,
        CompareFunc::Less => wgpu::CompareFunction::Less,
        CompareFunc::LessEqual => wgpu::CompareFunction::LessEqual,
        CompareFunc::Greater => wgpu::CompareFunction::Greater,
        CompareFunc::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
        CompareFunc::Equal => wgpu::CompareFunction::Equal,
        CompareFunc::NotEqual => wgpu::CompareFunction::NotEqual,
    }
}

pub(crate) fn to_wgpu_stencil_op(op: StencilOp) -> wgpu::StencilOperation {
    match op {
        StencilOp::Keep => wgpu::StencilOperation::Keep,
        StencilOp::Replace => wgpu::StencilOperation::Replace,
    }
}

fn to_wgpu_stencil_face(face: StencilFaceDesc) -> wgpu::StencilFaceState {
    wgpu::StencilFaceState {
        compare: to_wgpu_compare(face.compare),
        fail_op: to_wgpu_stencil_op(face.fail_op),
        depth_fail_op: to_wgpu_stencil_op(face.depth_fail_op),
        pass_op: to_wgpu_stencil_op(face.pass_op),
    }
}

pub(crate) fn to_wgpu_depth_stencil(desc: DepthStencilDesc) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: to_wgpu_format(desc.format),
        depth_write_enabled: Some(desc.depth_write_enabled),
        depth_compare: Some(to_wgpu_compare(desc.depth_compare)),
        stencil: wgpu::StencilState {
            front: to_wgpu_stencil_face(desc.stencil.front),
            back: to_wgpu_stencil_face(desc.stencil.back),
            read_mask: desc.stencil.read_mask,
            write_mask: desc.stencil.write_mask,
        },
        bias: wgpu::DepthBiasState {
            constant: desc.bias.constant,
            slope_scale: desc.bias.slope_scale,
            clamp: desc.bias.clamp,
        },
    }
}

pub(crate) fn to_wgpu_index_format(format: IndexFormat) -> wgpu::IndexFormat {
    match format {
        IndexFormat::Uint16 => wgpu::IndexFormat::Uint16,
        IndexFormat::Uint32 => wgpu::IndexFormat::Uint32,
    }
}

pub(crate) fn to_wgpu_load_color_for_format(
    op: LoadOp<Color>,
    format: TextureFormat,
) -> wgpu::LoadOp<wgpu::Color> {
    match op {
        LoadOp::Load => wgpu::LoadOp::Load,
        LoadOp::Clear(color) => wgpu::LoadOp::Clear(crate::to_wgpu_color_for_format(color, format)),
    }
}

pub(crate) fn to_wgpu_load_f32(op: LoadOp<f32>) -> wgpu::LoadOp<f32> {
    match op {
        LoadOp::Load => wgpu::LoadOp::Load,
        LoadOp::Clear(v) => wgpu::LoadOp::Clear(v),
    }
}
pub(crate) fn to_wgpu_load_u32(op: LoadOp<u32>) -> wgpu::LoadOp<u32> {
    match op {
        LoadOp::Load => wgpu::LoadOp::Load,
        LoadOp::Clear(v) => wgpu::LoadOp::Clear(v),
    }
}
pub(crate) fn to_wgpu_store(op: StoreOp) -> wgpu::StoreOp {
    match op {
        StoreOp::Store => wgpu::StoreOp::Store,
        StoreOp::Discard => wgpu::StoreOp::Discard,
    }
}
#[cfg(test)]
#[path = "backend_wgpu_convert_tests.rs"]
mod tests;
