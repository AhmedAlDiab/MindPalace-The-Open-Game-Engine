use crate::mesh::Vertex3D;
use crate::textured::Pipeline3DConfig;
use crate::uniforms::{ObjectUniform, SceneUniform};

/// Depth format used by every 3D pass.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// Compiled depth-tested, back-face-culled lit mesh pipeline.
pub struct Pipeline3D {
    pipeline: wgpu::RenderPipeline,
    pub scene_layout: wgpu::BindGroupLayout,
    pub object_layout: wgpu::BindGroupLayout,
    pub texture_layout: Option<wgpu::BindGroupLayout>,
}

fn uniform_layout(device: &wgpu::Device, label: &str, size: u64) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size),
            },
            count: None,
        }],
    })
}

impl Pipeline3D {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, format, shader_source))
    }

    pub async fn new_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        Self::new_with_config_async(device, format, shader_source, Pipeline3DConfig::default())
            .await
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new_with_config(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_with_config_async(
            device,
            format,
            shader_source,
            config,
        ))
    }

    pub async fn new_with_config_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        if config.sample_count != 1 {
            return Err(format!(
                "unsupported 3D sample_count {} (MSAA rendering is not implemented; only 1 is supported)",
                config.sample_count
            ));
        }
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mp-3d-shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
        let compilation = module.get_compilation_info().await;
        let errors: Vec<String> = compilation
            .messages
            .iter()
            .filter(|message| message.message_type == wgpu::CompilationMessageType::Error)
            .map(|message| message.message.clone())
            .collect();
        if !errors.is_empty() {
            let _ = scope.pop().await;
            return Err(errors.join("\n"));
        }

        let scene_layout = uniform_layout(
            device,
            "mp-3d-scene-layout",
            core::mem::size_of::<SceneUniform>() as u64,
        );
        let object_layout = uniform_layout(
            device,
            "mp-3d-object-layout",
            core::mem::size_of::<ObjectUniform>() as u64,
        );
        let texture_layout = if config.textured {
            Some(
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("mp-3d-texture-layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                }),
            )
        } else {
            None
        };
        let mut layouts: Vec<Option<&wgpu::BindGroupLayout>> =
            vec![Some(&scene_layout), Some(&object_layout)];
        if let Some(ref tex) = texture_layout {
            layouts.push(Some(tex));
        }
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mp-3d-pipeline-layout"),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });

        let buffers = [Some(Vertex3D::LAYOUT)];
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend: config
                .alpha_blend
                .then_some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mp-3d-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: config.sample_count,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        if let Some(error) = scope.pop().await {
            return Err(format!("{error:?}"));
        }

        Ok(Self {
            pipeline,
            scene_layout,
            object_layout,
            texture_layout,
        })
    }

    pub fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }
}
