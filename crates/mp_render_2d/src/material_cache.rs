//! Format-keyed GPU pipeline cache for custom `Material2d` fragment shaders.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::material::{MaterialUniform, validate_material_wgsl_async};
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

/// One generation of ring-allocated viewport/material/quad uniform buffers.
struct MaterialUniformGen {
    viewport: wgpu::Buffer,
    material: wgpu::Buffer,
    quad: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Growable dynamic-offset uniform ring; the current generation is replaced
/// immediately on growth because recorded commands retain their own refs.
struct MaterialUniformRing {
    current: MaterialUniformGen,
    stride: u64,
    capacity: u32,
    next: u32,
}

/// Compiled custom 2D material pipeline retaining its source for format rebuilds.
pub struct Material2dPipeline {
    source: String,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    device: wgpu::Device,
    uniforms: Mutex<MaterialUniformRing>,
    format: wgpu::TextureFormat,
}

impl Material2dPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn compile(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        user_src: &str,
    ) -> Result<Self, String> {
        pollster::block_on(Self::compile_async(device, format, user_src))
    }

    /// Compile the material and validate its initial uniform bindings.
    pub async fn compile_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        user_src: &str,
    ) -> Result<Self, String> {
        let wrapped = validate_material_wgsl_async(device, user_src).await?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let (pipeline, bgl) = build_pipeline(device, format, &wrapped);
        let stride = align_up(
            core::mem::size_of::<MaterialUniform>() as u64,
            device.limits().min_uniform_buffer_offset_alignment as u64,
        );
        let uniforms = Mutex::new(MaterialUniformRing::new(device, &bgl, stride, 64));
        let pending = scope.pop();
        if let Some(err) = pending.await {
            return Err(format!("{err:?}"));
        }
        Ok(Self {
            source: user_src.to_owned(),
            pipeline,
            bgl,
            device: device.clone(),
            uniforms,
            format,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Reset dynamic uniform ring slots for a new submission. Call once per new
    /// frame after the previous frame's command buffer has been submitted.
    pub fn begin_frame(&self) {
        let mut ring = self.uniforms.lock().unwrap_or_else(|e| e.into_inner());
        ring.begin_frame();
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
        let mut ring = self.uniforms.lock().unwrap_or_else(|e| e.into_inner());
        let offset = ring.alloc(&self.device, &self.bgl);
        queue.write_buffer(&ring.current.viewport, offset, bytemuck::bytes_of(&vp));
        queue.write_buffer(&ring.current.material, offset, bytemuck::bytes_of(&params));
        queue.write_buffer(&ring.current.quad, offset, bytemuck::bytes_of(&quad));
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
        let offsets = [offset as u32; 3];
        pass.set_bind_group(0, &ring.current.bind_group, &offsets);
        pass.draw(0..6, 0..1);
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(device, format))
    }

    /// Rebuild the pipeline and bind group without changing its uniform ring.
    pub async fn rebuild_for_format_async(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        let wrapped = validate_material_wgsl_async(device, &self.source).await?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let (pipeline, bgl) = build_pipeline(device, format, &wrapped);
        let ring = self.uniforms.get_mut().unwrap_or_else(|e| e.into_inner());
        let bind_group = make_uniform_bind_group(
            device,
            &bgl,
            &ring.current.viewport,
            &ring.current.material,
            &ring.current.quad,
        );
        let pending = scope.pop();
        if let Some(err) = pending.await {
            return Err(format!("{err:?}"));
        }
        ring.current.bind_group = bind_group;
        self.pipeline = pipeline;
        self.bgl = bgl;
        self.format = format;
        Ok(())
    }
}

fn align_up(value: u64, alignment: u64) -> u64 {
    let alignment = alignment.max(1);
    let rem = value % alignment;
    if rem == 0 {
        value
    } else {
        value + (alignment - rem)
    }
}

fn make_uniform_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    viewport: &wgpu::Buffer,
    material: &wgpu::Buffer,
    quad: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let entry = |binding, buffer, size| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer,
            offset: 0,
            size: wgpu::BufferSize::new(size),
        }),
    };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mp-mat-bg"),
        layout: bgl,
        entries: &[
            entry(0, viewport, core::mem::size_of::<ViewportUniform>() as u64),
            entry(1, material, core::mem::size_of::<MaterialUniform>() as u64),
            entry(2, quad, core::mem::size_of::<MaterialQuadUniform>() as u64),
        ],
    })
}

impl MaterialUniformGen {
    fn new(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, stride: u64, capacity: u32) -> Self {
        let size = stride * u64::from(capacity);
        let mk_buf = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let viewport = mk_buf("mp-mat-viewport");
        let material = mk_buf("mp-mat-params");
        let quad = mk_buf("mp-mat-quad");
        let bind_group = make_uniform_bind_group(device, bgl, &viewport, &material, &quad);
        Self {
            viewport,
            material,
            quad,
            bind_group,
        }
    }
}

impl MaterialUniformRing {
    fn new(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, stride: u64, capacity: u32) -> Self {
        Self {
            current: MaterialUniformGen::new(device, bgl, stride, capacity),
            stride,
            capacity,
            next: 0,
        }
    }

    /// Reuse ring slots for a new submitted frame; capacity stays bounded by
    /// the maximum draws in one frame.
    fn begin_frame(&mut self) {
        self.next = 0;
    }

    fn alloc(&mut self, device: &wgpu::Device, bgl: &wgpu::BindGroupLayout) -> u64 {
        if self.next >= self.capacity {
            let capacity = self.capacity.saturating_mul(2).max(64);
            self.current = MaterialUniformGen::new(device, bgl, self.stride, capacity);
            self.capacity = capacity;
            self.next = 0;
        }
        let offset = u64::from(self.next) * self.stride;
        self.next += 1;
        offset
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
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load_or_reload(
        &mut self,
        device: &wgpu::Device,
        key: &str,
        user_src: &str,
    ) -> Result<(), String> {
        pollster::block_on(self.load_or_reload_async(device, key, user_src))
    }

    /// Await validation before replacing the material stored under `key`.
    pub async fn load_or_reload_async(
        &mut self,
        device: &wgpu::Device,
        key: &str,
        user_src: &str,
    ) -> Result<(), String> {
        let compiled = Material2dPipeline::compile_async(device, self.format, user_src).await?;
        self.pipelines.insert(key.to_owned(), compiled);
        Ok(())
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(device, format))
    }

    /// Revalidate materials for a new target format in cache key order.
    pub async fn rebuild_for_format_async(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        for pipe in self.pipelines.values_mut() {
            pipe.rebuild_for_format_async(device, format).await?;
        }
        self.format = format;
        Ok(())
    }

    /// Reset each material's dynamic uniform ring for a new submitted frame.
    pub fn begin_frame(&mut self) {
        for pipe in self.pipelines.values() {
            pipe.begin_frame();
        }
    }
}

fn build_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    wrapped_wgsl: &str,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mp-mat-module"),
        source: wgpu::ShaderSource::Wgsl(wrapped_wgsl.into()),
    });
    let ubuf = |binding, vis, size| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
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
    (pipeline, bgl)
}

#[cfg(all(test, not(all(target_arch = "wasm32", target_os = "unknown"))))]
mod tests {
    use super::*;

    #[test]
    fn material_ring_begin_frame_reuses_slots() {
        let h = crate::HeadlessRenderer::new(8, 8).unwrap();
        let d = &h.gpu().device;
        let src = "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }";
        let pipe =
            Material2dPipeline::compile(d, wgpu::TextureFormat::Rgba8UnormSrgb, src).unwrap();
        let Material2dPipeline { uniforms, bgl, .. } = &pipe;
        let mut ring = uniforms.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(ring.alloc(d, bgl), 0);
        while ring.next < ring.capacity {
            let _ = ring.alloc(d, bgl);
        }
        assert_eq!(ring.capacity, 64);
        ring.begin_frame();
        assert_eq!(ring.next, 0);
        assert_eq!(ring.alloc(d, bgl), 0);
        assert_eq!(ring.capacity, 64);
    }
}
