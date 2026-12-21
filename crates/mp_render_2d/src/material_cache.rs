//! Format-keyed GPU pipeline cache for custom `Material2d` fragment shaders.

use std::collections::BTreeMap;

use crate::material::{MaterialUniform, validate_material_wgsl};
use crate::pipeline::{CameraView, ViewportRect, ViewportUniform};

/// Per-draw quad transform/tint uniform matching `MaterialQuad` in WGSL (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialQuadUniform {
    pub center_size: [f32; 4],
    pub color: [f32; 4],
    pub rot: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<MaterialQuadUniform>() == 48);

/// Compiled custom 2D material pipeline retaining its source for format rebuilds.
pub struct Material2dPipeline {
    source: String,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    viewport_buf: wgpu::Buffer,
    mat_buf: wgpu::Buffer,
    quad_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    format: wgpu::TextureFormat,
}

impl Material2dPipeline {
    pub fn compile(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        user_src: &str,
    ) -> Result<Self, String> {
        let wrapped = validate_material_wgsl(device, user_src)?;
        let (pipeline, bgl) = build_pipeline(device, format, &wrapped)?;
        let mk_buf = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let viewport_buf = mk_buf(
            "mp-mat-viewport",
            core::mem::size_of::<ViewportUniform>() as u64,
        );
        let mat_buf = mk_buf(
            "mp-mat-params",
            core::mem::size_of::<MaterialUniform>() as u64,
        );
        let quad_buf = mk_buf(
            "mp-mat-quad",
            core::mem::size_of::<MaterialQuadUniform>() as u64,
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-mat-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: mat_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: quad_buf.as_entire_binding(),
                },
            ],
        });
        Ok(Self {
            source: user_src.to_owned(),
            pipeline,
            bgl,
            viewport_buf,
            mat_buf,
            quad_buf,
            bind_group,
            format,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_quad(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        quad: MaterialQuadUniform,
        params: MaterialUniform,
    ) {
        let vp = ViewportUniform::new(canvas, camera);
        queue.write_buffer(&self.viewport_buf, 0, bytemuck::bytes_of(&vp));
        queue.write_buffer(&self.mat_buf, 0, bytemuck::bytes_of(&params));
        queue.write_buffer(&self.quad_buf, 0, bytemuck::bytes_of(&quad));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-mat-pass"),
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
        if let Some(r) = viewport {
            pass.set_viewport(r.x, r.y, r.width, r.height, 0.0, 1.0);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }

    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        let wrapped = validate_material_wgsl(device, &self.source)?;
        let (pipeline, bgl) = build_pipeline(device, format, &wrapped)?;
        self.pipeline = pipeline;
        self.bgl = bgl;
        self.format = format;
        Ok(())
    }
}

/// Cache of custom `Material2d` pipelines keyed by normalized shader path/name.
pub struct Material2dCache {
    format: wgpu::TextureFormat,
    pipelines: BTreeMap<String, Material2dPipeline>,
}

impl Material2dCache {
    pub fn new(format: wgpu::TextureFormat) -> Self {
        Self {
            format,
            pipelines: BTreeMap::new(),
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn get(&self, key: &str) -> Option<&Material2dPipeline> {
        self.pipelines.get(key)
    }

    pub fn len(&self) -> usize {
        self.pipelines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pipelines.is_empty()
    }

    /// Compile and store `user_src` under `key`; on failure, preserves any
    /// previously valid pipeline for `key`.
    pub fn load_or_reload(
        &mut self,
        device: &wgpu::Device,
        key: &str,
        user_src: &str,
    ) -> Result<(), String> {
        let compiled = Material2dPipeline::compile(device, self.format, user_src)?;
        self.pipelines.insert(key.to_owned(), compiled);
        Ok(())
    }

    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        for pipe in self.pipelines.values_mut() {
            pipe.rebuild_for_format(device, format)?;
        }
        self.format = format;
        Ok(())
    }
}

fn build_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    wrapped_wgsl: &str,
) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout), String> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mp-mat-module"),
        source: wgpu::ShaderSource::Wgsl(wrapped_wgsl.into()),
    });
    let ubuf = |binding, vis, size| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size),
        },
        count: None,
    };
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mp-mat-bgl"),
        entries: &[
            ubuf(
                0,
                wgpu::ShaderStages::VERTEX,
                core::mem::size_of::<ViewportUniform>() as u64,
            ),
            ubuf(
                1,
                wgpu::ShaderStages::FRAGMENT,
                core::mem::size_of::<MaterialUniform>() as u64,
            ),
            ubuf(
                2,
                wgpu::ShaderStages::VERTEX,
                core::mem::size_of::<MaterialQuadUniform>() as u64,
            ),
        ],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mp-mat-layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mp-mat-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    });
    if let Some(err) = pollster::block_on(scope.pop()) {
        return Err(format!("{err:?}"));
    }
    Ok((pipeline, bgl))
}
