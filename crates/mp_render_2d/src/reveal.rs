//! Offscreen `Rgba8Unorm` 2D reveal / fog-of-war mask pass (GLES3-safe).

use crate::blend::BlendMode2D;
use crate::mask::MaskMode;
use crate::pipeline::{CameraView, ViewportRect};
use crate::polygon::PolygonBatch;
use crate::polygon_pipeline::PolygonPipeline;

const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const REVEAL_COMPOSITE_SHADER: &str = "
@group(0) @binding(0) var<uniform> fog_color: vec4<f32>;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_sampler: sampler;
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let p = pos[idx];
    return VsOut(vec4<f32>(p, 0.0, 1.0), vec2<f32>((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5));
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let revealed = clamp(textureSample(mask_tex, mask_sampler, in.uv).r, 0.0, 1.0);
    return vec4<f32>(fog_color.rgb, fog_color.a * (1.0 - revealed));
}";

/// Offscreen reveal mask accumulator + fullscreen fog composite pass.
pub struct RevealMaskPass {
    mask_tex: wgpu::Texture,
    mask_view: wgpu::TextureView,
    width: u32,
    height: u32,
    poly_pipeline: PolygonPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    composite_bgl: wgpu::BindGroupLayout,
    composite_bg: wgpu::BindGroup,
    composite_module: wgpu::ShaderModule,
    target_format: wgpu::TextureFormat,
    fog_buffer: wgpu::Buffer,
    sampler: wgpu::Sampler,
}

impl RevealMaskPass {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, target_format, width, height))
    }

    /// Validate the initial mask resources and fog composite pipeline.
    pub async fn new_async(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let poly_pipeline = PolygonPipeline::new_async(device, MASK_FORMAT).await?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let width = width.max(1);
        let height = height.max(1);
        let (mask_tex, mask_view) = create_mask_tex(device, width, height);
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mp-reveal-composite-shader"),
            source: wgpu::ShaderSource::Wgsl(REVEAL_COMPOSITE_SHADER.into()),
        });
        let bgl_entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mp-reveal-bgl"),
            entries: &[
                bgl_entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
                bgl_entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                bgl_entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let composite_pipeline =
            build_composite_pipeline(device, &composite_bgl, &composite_module, target_format);
        let fog_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-reveal-fog-uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let composite_bg = make_bg(device, &composite_bgl, &fog_buffer, &mask_view, &sampler);
        let pending = scope.pop();
        if let Some(err) = pending.await {
            return Err(format!("{err:?}"));
        }
        Ok(Self {
            mask_tex,
            mask_view,
            width,
            height,
            poly_pipeline,
            composite_pipeline,
            composite_bgl,
            composite_bg,
            composite_module,
            target_format,
            fog_buffer,
            sampler,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    /// Rebuild only the format-dependent composite pipeline; on validation
    /// failure the previous pipeline and format remain active.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(device, format))
    }

    /// Validate a replacement composite before changing the target format.
    pub async fn rebuild_for_format_async(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.target_format == format {
            return Ok(());
        }
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline =
            build_composite_pipeline(device, &self.composite_bgl, &self.composite_module, format);
        let pending = scope.pop();
        if let Some(err) = pending.await {
            return Err(format!("{err:?}"));
        }
        self.composite_pipeline = pipeline;
        self.target_format = format;
        Ok(())
    }

    pub fn begin_frame(&mut self) {
        self.poly_pipeline.begin_frame();
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return;
        }
        let (mask_tex, mask_view) = create_mask_tex(device, width, height);
        self.composite_bg = make_bg(
            device,
            &self.composite_bgl,
            &self.fog_buffer,
            &mask_view,
            &self.sampler,
        );
        self.mask_tex = mask_tex;
        self.mask_view = mask_view;
        self.width = width;
        self.height = height;
    }

    /// Accumulate reveal shapes into the offscreen mask (`clear_mask = false` keeps
    /// previously explored regions for persistent fog-of-war).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_reveal_shapes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        canvas: (u32, u32),
        camera: CameraView,
        batch: &PolygonBatch,
        clear_mask: bool,
    ) {
        if clear_mask {
            let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mp-reveal-clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mask_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.poly_pipeline.render_ex(
            device,
            queue,
            encoder,
            &self.mask_view,
            canvas,
            camera,
            None::<ViewportRect>,
            batch,
            BlendMode2D::Additive,
            MaskMode::None,
            None,
            0,
        );
    }

    /// Composite fog over `target` wherever the reveal mask is dark.
    pub fn composite_fog(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        fog_color: [f32; 4],
    ) {
        queue.write_buffer(&self.fog_buffer, 0, bytemuck::bytes_of(&fog_color));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-reveal-composite-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.composite_pipeline);
        pass.set_bind_group(0, &self.composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn mask_texture(&self) -> &wgpu::Texture {
        &self.mask_tex
    }
}

fn build_composite_pipeline(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mp-reveal-layout"),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mp-reveal-composite"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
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
}

fn create_mask_tex(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mp-reveal-mask"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: MASK_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn make_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    fog: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mp-reveal-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: fog.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
