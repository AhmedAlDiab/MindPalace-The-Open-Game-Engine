//! Render pipeline, camera and viewport maths for the 2D quad renderer.
//!
//! The pipeline is format-keyed: surface formats can change when a window
//! moves between monitors or a foldable changes orientation. The vertex layout
//! is [`crate::QuadInstance::LAYOUT`], a 176-byte instanced vertex buffer. No
//! storage buffers are used.

use crate::blend::BlendMode2D;
use crate::quad::QuadInstance;
use crate::shader::DEFAULT_QUAD_SHADER;

pub use crate::camera_view::CameraView;

/// Sub-rectangle of the render target, in physical pixels. Used by
/// `mp preview --phone-frame` to letterbox the 9:20 content area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewportUniform {
    pub size: [f32; 4],
    pub camera: [f32; 4],
    pub params: [f32; 4],
}

impl ViewportUniform {
    pub fn new(canvas: (u32, u32), camera: CameraView) -> Self {
        let (sin, cos) = mp_core::sin_cos_rad(camera.rotation_rad);
        Self {
            size: [canvas.0.max(1) as f32, canvas.1.max(1) as f32, 0.0, 0.0],
            camera: [camera.x, camera.y, camera.zoom.max(0.01_f32.next_up()), 0.0],
            params: [cos, sin, 0.0, 0.0],
        }
    }
}

/// A compiled quad pipeline set (`Alpha`, `Additive`, `Multiply`) with
/// caller-owned dynamic offset viewport uniform slots.
pub struct QuadPipeline {
    pipelines: [wgpu::RenderPipeline; 3],
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
}

impl QuadPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, format, shader_source))
    }

    /// Compile the shader and validate the format-specific pipelines.
    pub async fn new_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mp-quad-shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let pending = scope.pop();
        let compilation = module.get_compilation_info().await;
        let errors: Vec<String> = compilation
            .messages
            .iter()
            .filter(|message| message.message_type == wgpu::CompilationMessageType::Error)
            .map(|message| message.message.clone())
            .collect();
        let shader_error = pending.await;
        if !errors.is_empty() {
            return Err(errors.join("\n"));
        }
        if let Some(error) = shader_error {
            return Err(format!("{error:?}"));
        }

        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let candidate = Self::create(device, format, &module);
        let pending = scope.pop();
        if let Some(error) = pending.await {
            return Err(format!("{error:?}"));
        }
        Ok(candidate)
    }

    fn create(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        module: &wgpu::ShaderModule,
    ) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mp-quad-bind-group-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            core::mem::size_of::<ViewportUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mp-quad-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let buffers = [Some(QuadInstance::LAYOUT)];
        let make_pipeline = |blend: BlendMode2D| {
            let targets = [Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend.wgpu_blend_state()),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mp-quad-pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = [
            make_pipeline(BlendMode2D::Alpha),
            make_pipeline(BlendMode2D::Additive),
            make_pipeline(BlendMode2D::Multiply),
        ];

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mp-quad-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        Self {
            pipelines,
            bind_group_layout,
            sampler,
        }
    }

    pub fn create_bind_group(
        &self,
        device: &wgpu::Device,
        viewport_buffer: &wgpu::Buffer,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-quad-bind-group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: viewport_buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(core::mem::size_of::<ViewportUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    pub fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipelines[0]
    }

    pub fn pipeline_for(&self, blend: BlendMode2D) -> &wgpu::RenderPipeline {
        &self.pipelines[blend.index()]
    }
}

impl Default for ViewportUniform {
    fn default() -> Self {
        Self::new((1, 1), CameraView::default())
    }
}

/// The default shader source, re-exported for tooling and hot reload.
pub const DEFAULT_SHADER: &str = DEFAULT_QUAD_SHADER;

/// Fit a content rectangle with `content_aspect` (width / height) inside
/// `(width, height)` and centre it. The result never exceeds the target.
pub fn fit_viewport(width: u32, height: u32, content_aspect: f32) -> ViewportRect {
    let width = width as f32;
    let height = height.max(1) as f32;
    let aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let window_aspect = width / height;
    if window_aspect > aspect {
        // Target is wider than the content: pillarbox.
        let content_width = height * aspect;
        ViewportRect {
            x: (width - content_width) * 0.5,
            y: 0.0,
            width: content_width,
            height,
        }
    } else {
        // Target is taller than the content: letterbox.
        let content_height = width / aspect;
        ViewportRect {
            x: 0.0,
            y: (height - content_height) * 0.5,
            width,
            height: content_height,
        }
    }
}

/// Scales a 9:20 content rectangle into `(width, height)` and centres it.
pub fn phone_viewport(width: u32, height: u32) -> ViewportRect {
    fit_viewport(width, height, 9.0 / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_viewport_fits_inside_target() {
        let rect = phone_viewport(1000, 1000);
        assert!(rect.x >= 0.0 && rect.y >= 0.0);
        assert!(rect.width <= 1000.0 && rect.height <= 1000.0);
        assert!((rect.width / rect.height - 9.0 / 20.0).abs() < 1.0e-4);
    }

    #[test]
    fn fit_viewport_letterboxes_and_pillarboxes() {
        let wide = fit_viewport(200, 100, 1.0);
        assert!((wide.width - 100.0).abs() < 1.0e-4);
        assert!((wide.x - 50.0).abs() < 1.0e-4);

        let tall = fit_viewport(100, 200, 1.0);
        assert!((tall.height - 100.0).abs() < 1.0e-4);
        assert!((tall.y - 50.0).abs() < 1.0e-4);
    }

    #[test]
    fn viewport_uniform_is_48_bytes() {
        assert_eq!(core::mem::size_of::<ViewportUniform>(), 48);
    }
}
