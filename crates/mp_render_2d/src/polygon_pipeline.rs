//! GLES3-safe indexed 2D polygon render pipeline sharing [`ViewportUniform`].

use crate::blend::BlendMode2D;
use crate::mask::MaskMode;
use crate::pipeline::{CameraView, ViewportRect, ViewportUniform};
use crate::polygon::{PolygonBatch, PolygonVertex};

/// Minimal GLES3-safe WGSL shader for vertex-colored 2D polygon meshes.
pub const POLYGON_SHADER: &str = r#"
struct Viewport {
    size: vec4<f32>,
    camera: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let half_screen = max(viewport.size.xy, vec2<f32>(1.0)) * 0.5;
    let delta = v.pos - viewport.camera.xy;
    let centered = vec2<f32>(
        viewport.params.x * delta.x + viewport.params.y * delta.y,
        -viewport.params.y * delta.x + viewport.params.x * delta.y
    ) * viewport.camera.z;
    let ndc = centered / half_screen;
    var out: VsOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

/// Format-keyed pipeline and reusable vertex/index buffers for [`PolygonBatch`].
pub struct PolygonPipeline {
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    pipelines: [[Option<wgpu::RenderPipeline>; 4]; 3],
    viewport_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    vertex_cap: u64,
    index_cap: u64,
    v_offset: u64,
    i_offset: u64,
    format: wgpu::TextureFormat,
}

impl PolygonPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, format))
    }

    /// Validate the default polygon pipeline and initial buffers and bindings.
    pub async fn new_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mp-polygon-shader"),
            source: wgpu::ShaderSource::Wgsl(POLYGON_SHADER.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mp-polygon-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        core::mem::size_of::<ViewportUniform>() as u64,
                    ),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mp-polygon-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let default_pipe = build_poly_pipeline(
            device,
            &module,
            &layout,
            format,
            BlendMode2D::Alpha,
            MaskMode::None,
        );
        let mut pipelines: [[Option<wgpu::RenderPipeline>; 4]; 3] = Default::default();
        pipelines[BlendMode2D::Alpha.index()][MaskMode::None.index()] = Some(default_pipe);
        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-polygon-viewport"),
            size: core::mem::size_of::<ViewportUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-polygon-bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport_buffer.as_entire_binding(),
            }],
        });
        let (vertex_buffer, vertex_cap) =
            alloc_buf(device, "mp-poly-vb", wgpu::BufferUsages::VERTEX, 256 * 32);
        let (index_buffer, index_cap) =
            alloc_buf(device, "mp-poly-ib", wgpu::BufferUsages::INDEX, 512 * 4);
        let pending = scope.pop();
        if let Some(err) = pending.await {
            return Err(format!("{err:?}"));
        }
        Ok(Self {
            module,
            layout,
            pipelines,
            viewport_buffer,
            bind_group,
            vertex_buffer,
            index_buffer,
            vertex_cap,
            index_cap,
            v_offset: 0,
            i_offset: 0,
            format,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn begin_frame(&mut self) {
        self.v_offset = 0;
        self.i_offset = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &PolygonBatch,
    ) {
        self.render_ex(
            device,
            queue,
            encoder,
            target,
            canvas,
            camera,
            viewport,
            batch,
            BlendMode2D::Alpha,
            MaskMode::None,
            None,
            0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_ex(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &PolygonBatch,
        blend: BlendMode2D,
        mask: MaskMode,
        stencil_view: Option<&wgpu::TextureView>,
        stencil_ref: u32,
    ) {
        if batch.is_empty() {
            return;
        }
        let eff_mask = if stencil_view.is_some() {
            mask
        } else {
            MaskMode::None
        };
        let slot = &mut self.pipelines[blend.index()][eff_mask.index()];
        if slot.is_none() {
            *slot = Some(build_poly_pipeline(
                device,
                &self.module,
                &self.layout,
                self.format,
                blend,
                eff_mask,
            ));
        }
        let uniform = ViewportUniform::new(canvas, camera);
        queue.write_buffer(&self.viewport_buffer, 0, bytemuck::bytes_of(&uniform));
        let vbytes = bytemuck::cast_slice(batch.vertices());
        let ibytes = bytemuck::cast_slice(batch.indices());
        let vlen = vbytes.len() as u64;
        let ilen = ibytes.len() as u64;
        if self.v_offset.saturating_add(vlen) > self.vertex_cap {
            let (b, cap) = alloc_buf(
                device,
                "mp-poly-vb",
                wgpu::BufferUsages::VERTEX,
                self.vertex_cap.saturating_mul(2).max(vlen),
            );
            self.vertex_buffer = b;
            self.vertex_cap = cap;
            self.v_offset = 0;
        }
        if self.i_offset.saturating_add(ilen) > self.index_cap {
            let (b, cap) = alloc_buf(
                device,
                "mp-poly-ib",
                wgpu::BufferUsages::INDEX,
                self.index_cap.saturating_mul(2).max(ilen),
            );
            self.index_buffer = b;
            self.index_cap = cap;
            self.i_offset = 0;
        }
        let vo = self.v_offset;
        let io = self.i_offset;
        self.v_offset += (vlen + 3) & !3;
        self.i_offset += (ilen + 3) & !3;
        queue.write_buffer(&self.vertex_buffer, vo, vbytes);
        queue.write_buffer(&self.index_buffer, io, ibytes);

        let ds = stencil_view.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: None,
            stencil_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-polygon-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: ds,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(r) = viewport {
            pass.set_viewport(r.x, r.y, r.width, r.height, 0.0, 1.0);
        }
        if let Some(pipe) = self.pipelines[blend.index()][eff_mask.index()].as_ref() {
            pass.set_pipeline(pipe);
        }
        if !matches!(eff_mask, MaskMode::None) {
            pass.set_stencil_reference(stencil_ref);
        }
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(vo..vo + vlen));
        pass.set_index_buffer(
            self.index_buffer.slice(io..io + ilen),
            wgpu::IndexFormat::Uint32,
        );
        pass.draw_indexed(0..batch.indices().len() as u32, 0, 0..1);
    }
}

fn build_poly_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    blend: BlendMode2D,
    mask: MaskMode,
) -> wgpu::RenderPipeline {
    let buffers = [Some(PolygonVertex::LAYOUT)];
    let write_mask = if matches!(mask, MaskMode::WriteMask) {
        wgpu::ColorWrites::empty()
    } else {
        wgpu::ColorWrites::ALL
    };
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(blend.wgpu_blend_state()),
        write_mask,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mp-polygon-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: mask.depth_stencil_state(),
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

fn alloc_buf(
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    min: u64,
) -> (wgpu::Buffer, u64) {
    let size = min.max(64).next_power_of_two();
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    (buf, size)
}
