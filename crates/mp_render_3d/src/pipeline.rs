use mp_render::{
    AsyncGpuBackend, BindGroupLayoutEntryDesc, BindGroupLayoutId, BindingType, BlendModeDesc,
    ColorWriteMask, CompareFunc, CullMode, DepthStencilDesc, GpuBackend, PipelineDesc, PipelineId,
    ShaderStage, TextureFormat,
};

use crate::mesh::Vertex3D;
use crate::textured::Pipeline3DConfig;
use crate::uniforms::{ObjectUniform, SceneUniform};

/// Scene depth format (Reverse-Z `[1, 0]` for maximum far-plane precision).
pub const DEPTH_FORMAT: TextureFormat = TextureFormat::Depth32Float;
/// Reverse-Z clear depth value (far plane).
pub const DEPTH_CLEAR_VALUE: f32 = 0.0;
/// Reverse-Z depth comparison function (nearest fragments win).
pub const DEPTH_COMPARE: CompareFunc = CompareFunc::Greater;

/// Compiled depth-tested, back-face-culled lit mesh pipeline.
pub struct Pipeline3D {
    pipeline: PipelineId,
    /// Scene layout.
    pub scene_layout: BindGroupLayoutId,
    /// Object layout.
    pub object_layout: BindGroupLayoutId,
    /// Texture layout.
    pub texture_layout: Option<BindGroupLayoutId>,
}

fn uniform_layout(
    backend: &mut dyn GpuBackend,
    label: &str,
    size: u64,
) -> Result<BindGroupLayoutId, String> {
    backend
        .create_bind_group_layout(
            label,
            &[BindGroupLayoutEntryDesc {
                binding: 0,
                visibility: ShaderStage::VERTEX_FRAGMENT,
                ty: BindingType::UniformBuffer {
                    has_dynamic_offset: true,
                    min_binding_size: size,
                },
            }],
        )
        .map_err(|e| e.to_string())
}

impl Pipeline3D {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Create a new instance.
    pub fn new(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        Self::new_with_config(backend, format, shader_source, Pipeline3DConfig::default())
    }

    /// New async.
    pub async fn new_async<B: AsyncGpuBackend>(
        backend: &mut B,
        format: TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        Self::new_with_config_async(backend, format, shader_source, Pipeline3DConfig::default())
            .await
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// New with config.
    pub fn new_with_config(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        shader_source: &str,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        let (scene_layout, object_layout, texture_layout, layouts) =
            create_layouts(backend, config)?;
        let desc = pipeline_desc(shader_source, &layouts, format, config);
        let pipeline = match backend.create_pipeline(&desc) {
            Ok(p) => p,
            Err(error) => {
                destroy_layouts(backend, scene_layout, object_layout, texture_layout);
                return Err(error.to_string());
            }
        };
        Ok(Self {
            pipeline,
            scene_layout,
            object_layout,
            texture_layout,
        })
    }

    /// New with config async.
    pub async fn new_with_config_async<B: AsyncGpuBackend>(
        backend: &mut B,
        format: TextureFormat,
        shader_source: &str,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        if config.sample_count != 1 && config.sample_count != 4 {
            return Err(format!(
                "unsupported 3D sample_count {} (only 1 and 4 are supported)",
                config.sample_count
            ));
        }
        if let Err(error) = backend
            .validate_wgsl_async("mp-3d-shader", shader_source)
            .await
        {
            return Err(error.to_string());
        }
        let (scene_layout, object_layout, texture_layout, layouts) =
            create_layouts(backend, config)?;
        let desc = pipeline_desc(shader_source, &layouts, format, config);
        let pipeline = match backend.create_pipeline_checked_async(&desc).await {
            Ok(p) => p,
            Err(error) => {
                destroy_layouts(backend, scene_layout, object_layout, texture_layout);
                return Err(error.to_string());
            }
        };
        Ok(Self {
            pipeline,
            scene_layout,
            object_layout,
            texture_layout,
        })
    }

    /// Pipeline identifier.
    pub fn pipeline_id(&self) -> PipelineId {
        self.pipeline
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_pipeline(self.pipeline);
        destroy_layouts(
            backend,
            self.scene_layout,
            self.object_layout,
            self.texture_layout,
        );
    }
}

fn create_layouts(
    backend: &mut dyn GpuBackend,
    config: Pipeline3DConfig,
) -> Result<
    (
        BindGroupLayoutId,
        BindGroupLayoutId,
        Option<BindGroupLayoutId>,
        Vec<BindGroupLayoutId>,
    ),
    String,
> {
    if config.sample_count != 1 && config.sample_count != 4 {
        return Err(format!(
            "unsupported 3D sample_count {} (only 1 and 4 are supported)",
            config.sample_count
        ));
    }
    let scene_layout = uniform_layout(
        backend,
        "mp-3d-scene-layout",
        core::mem::size_of::<SceneUniform>() as u64,
    )?;
    let object_layout = match uniform_layout(
        backend,
        "mp-3d-object-layout",
        core::mem::size_of::<ObjectUniform>() as u64,
    ) {
        Ok(l) => l,
        Err(error) => {
            backend.destroy_bind_group_layout(scene_layout);
            return Err(error);
        }
    };
    let texture_layout = if config.textured {
        match backend.create_bind_group_layout(
            "mp-3d-texture-layout",
            &[
                BindGroupLayoutEntryDesc {
                    binding: 0,
                    visibility: ShaderStage::FRAGMENT,
                    ty: BindingType::Texture2D { filterable: true },
                },
                BindGroupLayoutEntryDesc {
                    binding: 1,
                    visibility: ShaderStage::FRAGMENT,
                    ty: BindingType::SamplerFiltering,
                },
            ],
        ) {
            Ok(l) => Some(l),
            Err(error) => {
                backend.destroy_bind_group_layout(object_layout);
                backend.destroy_bind_group_layout(scene_layout);
                return Err(error.to_string());
            }
        }
    } else {
        None
    };
    let mut layouts = vec![scene_layout, object_layout];
    if let Some(tex) = texture_layout {
        layouts.push(tex);
    }
    Ok((scene_layout, object_layout, texture_layout, layouts))
}

fn destroy_layouts(
    backend: &mut dyn GpuBackend,
    scene: BindGroupLayoutId,
    object: BindGroupLayoutId,
    texture: Option<BindGroupLayoutId>,
) {
    if let Some(tex) = texture {
        backend.destroy_bind_group_layout(tex);
    }
    backend.destroy_bind_group_layout(object);
    backend.destroy_bind_group_layout(scene);
}

fn pipeline_desc<'a>(
    shader_source: &'a str,
    layouts: &'a [BindGroupLayoutId],
    format: TextureFormat,
    config: Pipeline3DConfig,
) -> PipelineDesc<'a> {
    PipelineDesc {
        label: "mp-3d-pipeline",
        wgsl: shader_source,
        vertex_entry: "vs_main",
        fragment_entry: Some("fs_main"),
        bind_group_layouts: layouts,
        vertex_buffers: &[Vertex3D::VERTEX_LAYOUT],
        color_format: Some(format),
        blend: config.alpha_blend.then_some(BlendModeDesc::Alpha),
        color_write_mask: ColorWriteMask::ALL,
        cull_mode: CullMode::Back,
        depth_stencil: Some(DepthStencilDesc {
            format: DEPTH_FORMAT,
            depth_write_enabled: !config.alpha_blend,
            depth_compare: DEPTH_COMPARE,
            stencil: mp_render::StencilStateDesc::default(),
            bias: mp_render::DepthBiasDesc::NONE,
        }),
        sample_count: config.sample_count,
    }
}
