//! GLES3-safe indexed 2D polygon render pipeline using [`mp_render::GpuBackend`].
//!
//! Uses per-frame append cursors (`v_offset`, `i_offset`, and dynamic-offset
//! `viewport_next`) reset in [`PolygonPipeline::begin_frame`] so multi-pass
//! single-submission frames never overwrite earlier passes' data.

use mp_render::{
    AsyncGpuBackend, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BindingType, BufferDesc, BufferId, BufferUsage, ColorAttachmentDesc, ColorWriteMask,
    CommandList, CullMode, DepthStencilAttachmentDesc, GpuBackend, IndexFormat, LoadOp,
    PipelineDesc, PipelineId, RenderPassDesc, RenderTargetRef, ShaderStage, StoreOp, TextureFormat,
    TextureId, Viewport,
};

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

/// Format-keyed pipeline and reusable vertex/index/viewport buffers for [`PolygonBatch`].
pub struct PolygonPipeline {
    bgl: BindGroupLayoutId,
    pipelines: [[Option<PipelineId>; 4]; 3],
    viewport_buffer: BufferId,
    viewport_stride: u64,
    viewport_cap: u32,
    viewport_next: u32,
    bind_group: BindGroupId,
    vertex_buffer: BufferId,
    index_buffer: BufferId,
    vertex_cap: u64,
    index_cap: u64,
    v_offset: u64,
    i_offset: u64,
    format: TextureFormat,
    deferred_buffers: Vec<BufferId>,
    deferred_bind_groups: Vec<BindGroupId>,
}

impl PolygonPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Create a new instance.
    pub fn new(backend: &mut impl AsyncGpuBackend, format: TextureFormat) -> Result<Self, String> {
        pollster::block_on(Self::new_async(backend, format))
    }

    /// Validate the default polygon pipeline and initial buffers and bindings.
    pub async fn new_async(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<Self, String> {
        let bgl = backend
            .create_bind_group_layout(
                "mp-polygon-bgl",
                &[BindGroupLayoutEntryDesc {
                    binding: 0,
                    visibility: ShaderStage::VERTEX,
                    ty: BindingType::UniformBuffer {
                        has_dynamic_offset: true,
                        min_binding_size: core::mem::size_of::<ViewportUniform>() as u64,
                    },
                }],
            )
            .map_err(|e| e.to_string())?;
        let default_pipe = match build_poly_pipeline_async(
            backend,
            bgl,
            format,
            BlendMode2D::Alpha,
            MaskMode::None,
        )
        .await
        {
            Ok(pipe) => pipe,
            Err(error) => {
                backend.destroy_bind_group_layout(bgl);
                return Err(error);
            }
        };
        let mut pipelines: [[Option<PipelineId>; 4]; 3] = Default::default();
        pipelines[BlendMode2D::Alpha.index()][MaskMode::None.index()] = Some(default_pipe);

        let viewport_stride = align_up(
            core::mem::size_of::<ViewportUniform>() as u64,
            u64::from(backend.limits().min_uniform_buffer_offset_alignment),
        );
        let viewport_cap = 64_u32;
        let (viewport_buffer, _) = match alloc_buf(
            backend,
            "mp-polygon-viewport",
            BufferUsage::UNIFORM,
            u64::from(viewport_cap) * viewport_stride,
        ) {
            Ok(pair) => pair,
            Err(error) => {
                backend.destroy_pipeline(default_pipe);
                backend.destroy_bind_group_layout(bgl);
                return Err(error);
            }
        };
        let bind_group = match make_poly_bg(backend, bgl, viewport_buffer) {
            Ok(bg) => bg,
            Err(error) => {
                backend.destroy_buffer(viewport_buffer);
                backend.destroy_pipeline(default_pipe);
                backend.destroy_bind_group_layout(bgl);
                return Err(error);
            }
        };
        let (vertex_buffer, vertex_cap) =
            match alloc_buf(backend, "mp-poly-vb", BufferUsage::VERTEX, 256 * 32) {
                Ok(pair) => pair,
                Err(error) => {
                    backend.destroy_bind_group(bind_group);
                    backend.destroy_buffer(viewport_buffer);
                    backend.destroy_pipeline(default_pipe);
                    backend.destroy_bind_group_layout(bgl);
                    return Err(error);
                }
            };
        let (index_buffer, index_cap) =
            match alloc_buf(backend, "mp-poly-ib", BufferUsage::INDEX, 512 * 4) {
                Ok(pair) => pair,
                Err(error) => {
                    backend.destroy_buffer(vertex_buffer);
                    backend.destroy_bind_group(bind_group);
                    backend.destroy_buffer(viewport_buffer);
                    backend.destroy_pipeline(default_pipe);
                    backend.destroy_bind_group_layout(bgl);
                    return Err(error);
                }
            };
        Ok(Self {
            bgl,
            pipelines,
            viewport_buffer,
            viewport_stride,
            viewport_cap,
            viewport_next: 0,
            bind_group,
            vertex_buffer,
            index_buffer,
            vertex_cap,
            index_cap,
            v_offset: 0,
            i_offset: 0,
            format,
            deferred_buffers: Vec::new(),
            deferred_bind_groups: Vec::new(),
        })
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Begin frame.
    pub fn begin_frame(&mut self) {
        self.v_offset = 0;
        self.i_offset = 0;
        self.viewport_next = 0;
    }

    /// Flush deferred.
    pub fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        for buf in self.deferred_buffers.drain(..) {
            backend.destroy_buffer(buf);
        }
        for bg in self.deferred_bind_groups.drain(..) {
            backend.destroy_bind_group(bg);
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Record.
    pub fn record(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &PolygonBatch,
    ) {
        self.record_ex(
            backend,
            cmd,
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
    /// Record ex.
    pub fn record_ex(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &PolygonBatch,
        blend: BlendMode2D,
        mask: MaskMode,
        stencil_texture: Option<TextureId>,
        stencil_ref: u32,
    ) {
        if self.v_offset == 0
            && self.i_offset == 0
            && self.viewport_next == 0
            && (!self.deferred_buffers.is_empty() || !self.deferred_bind_groups.is_empty())
        {
            self.flush_deferred(backend);
        }
        if batch.is_empty()
            || viewport.is_some_and(|r| {
                !r.x.is_finite()
                    || !r.y.is_finite()
                    || !r.width.is_finite()
                    || !r.height.is_finite()
                    || r.width <= 0.0
                    || r.height <= 0.0
            })
        {
            return;
        }
        let eff_mask = if stencil_texture.is_some() {
            mask
        } else {
            MaskMode::None
        };
        if self.pipelines[blend.index()][eff_mask.index()].is_none() {
            match build_poly_pipeline(backend, self.bgl, self.format, blend, eff_mask) {
                Ok(pipe) => self.pipelines[blend.index()][eff_mask.index()] = Some(pipe),
                Err(error) => {
                    log::error!("polygon pipeline creation failed: {error}");
                    return;
                }
            }
        }

        let vbytes = bytemuck::cast_slice(batch.vertices());
        let ibytes = bytemuck::cast_slice(batch.indices());
        let vlen = vbytes.len() as u64;
        let ilen = ibytes.len() as u64;
        if self.v_offset.saturating_add(vlen) > self.vertex_cap {
            match alloc_buf(
                backend,
                "mp-poly-vb",
                BufferUsage::VERTEX,
                self.vertex_cap.saturating_mul(2).max(vlen),
            ) {
                Ok((b, cap)) => {
                    let old = core::mem::replace(&mut self.vertex_buffer, b);
                    self.deferred_buffers.push(old);
                    self.vertex_cap = cap;
                    self.v_offset = 0;
                }
                Err(error) => {
                    log::error!("polygon vertex buffer growth failed: {error}");
                    return;
                }
            }
        }
        if self.i_offset.saturating_add(ilen) > self.index_cap {
            match alloc_buf(
                backend,
                "mp-poly-ib",
                BufferUsage::INDEX,
                self.index_cap.saturating_mul(2).max(ilen),
            ) {
                Ok((b, cap)) => {
                    let old = core::mem::replace(&mut self.index_buffer, b);
                    self.deferred_buffers.push(old);
                    self.index_cap = cap;
                    self.i_offset = 0;
                }
                Err(error) => {
                    log::error!("polygon index buffer growth failed: {error}");
                    return;
                }
            }
        }
        let vp_offset = match self.alloc_viewport(backend) {
            Ok(offset) => offset,
            Err(error) => {
                log::error!("polygon viewport ring growth failed: {error}");
                return;
            }
        };
        let uniform = ViewportUniform::new(canvas, camera);
        cmd.upload_buffer(
            self.viewport_buffer,
            vp_offset,
            bytemuck::bytes_of(&uniform),
        );
        let vo = self.v_offset;
        let io = self.i_offset;
        self.v_offset += (vlen + 3) & !3;
        self.i_offset += (ilen + 3) & !3;
        cmd.upload_buffer(self.vertex_buffer, vo, vbytes);
        cmd.upload_buffer(self.index_buffer, io, ibytes);

        let ds = stencil_texture.map(|texture| DepthStencilAttachmentDesc {
            texture,
            depth_load: None,
            depth_store: None,
            stencil_load: Some(LoadOp::Load),
            stencil_store: Some(StoreOp::Store),
        });
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-polygon-pass",
            color: Some(ColorAttachmentDesc::load(target)),
            depth_stencil: ds,
        });
        if let Some(r) = viewport {
            pass.set_viewport(Viewport {
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
                min_depth: 0.0,
                max_depth: 1.0,
            });
        }
        if let Some(pipe) = self.pipelines[blend.index()][eff_mask.index()] {
            pass.set_pipeline(pipe);
        }
        if !matches!(eff_mask, MaskMode::None) {
            pass.set_stencil_reference(stencil_ref);
        }
        pass.set_bind_group(0, self.bind_group, &[vp_offset as u32]);
        pass.set_vertex_buffer(0, self.vertex_buffer, vo, vlen);
        pass.set_index_buffer(self.index_buffer, io, ilen, IndexFormat::Uint32);
        pass.draw_indexed(0..batch.indices().len() as u32, 0, 0..1);
    }

    /// Destroy.
    pub fn destroy(mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        for row in self.pipelines {
            for pipe in row.into_iter().flatten() {
                backend.destroy_pipeline(pipe);
            }
        }
        backend.destroy_bind_group(self.bind_group);
        backend.destroy_buffer(self.viewport_buffer);
        backend.destroy_buffer(self.vertex_buffer);
        backend.destroy_buffer(self.index_buffer);
        backend.destroy_bind_group_layout(self.bgl);
    }

    fn alloc_viewport(&mut self, backend: &mut dyn GpuBackend) -> Result<u64, String> {
        if self.viewport_next >= self.viewport_cap {
            let cap = self.viewport_cap.saturating_mul(2).max(64);
            let (buf, _) = alloc_buf(
                backend,
                "mp-polygon-viewport",
                BufferUsage::UNIFORM,
                u64::from(cap) * self.viewport_stride,
            )?;
            let bg = match make_poly_bg(backend, self.bgl, buf) {
                Ok(bg) => bg,
                Err(error) => {
                    backend.destroy_buffer(buf);
                    return Err(error);
                }
            };
            let old_buf = core::mem::replace(&mut self.viewport_buffer, buf);
            let old_bg = core::mem::replace(&mut self.bind_group, bg);
            self.deferred_buffers.push(old_buf);
            self.deferred_bind_groups.push(old_bg);
            self.viewport_cap = cap;
            self.viewport_next = 0;
        }
        let offset = u64::from(self.viewport_next) * self.viewport_stride;
        self.viewport_next += 1;
        Ok(offset)
    }
}

fn poly_desc<'a>(
    layouts: &'a [BindGroupLayoutId],
    vb: &'a [mp_render::VertexBufferLayoutDesc<'a>],
    format: TextureFormat,
    blend: BlendMode2D,
    mask: MaskMode,
) -> PipelineDesc<'a> {
    PipelineDesc {
        label: "mp-polygon-pipeline",
        wgsl: POLYGON_SHADER,
        vertex_entry: "vs_main",
        fragment_entry: Some("fs_main"),
        bind_group_layouts: layouts,
        vertex_buffers: vb,
        color_format: Some(format),
        blend: Some(blend.to_blend_desc()),
        color_write_mask: if matches!(mask, MaskMode::WriteMask) {
            ColorWriteMask::EMPTY
        } else {
            ColorWriteMask::ALL
        },
        cull_mode: CullMode::None,
        depth_stencil: mask.depth_stencil_desc(),
        sample_count: 1,
    }
}

fn build_poly_pipeline(
    backend: &mut dyn GpuBackend,
    bgl: BindGroupLayoutId,
    format: TextureFormat,
    blend: BlendMode2D,
    mask: MaskMode,
) -> Result<PipelineId, String> {
    let layouts = [bgl];
    let vb = [PolygonVertex::VERTEX_LAYOUT];
    backend
        .create_pipeline(&poly_desc(&layouts, &vb, format, blend, mask))
        .map_err(|e| e.to_string())
}

async fn build_poly_pipeline_async(
    backend: &mut impl AsyncGpuBackend,
    bgl: BindGroupLayoutId,
    format: TextureFormat,
    blend: BlendMode2D,
    mask: MaskMode,
) -> Result<PipelineId, String> {
    let layouts = [bgl];
    let vb = [PolygonVertex::VERTEX_LAYOUT];
    backend
        .create_pipeline_checked_async(&poly_desc(&layouts, &vb, format, blend, mask))
        .await
        .map_err(|e| e.to_string())
}

fn make_poly_bg(
    backend: &mut dyn GpuBackend,
    bgl: BindGroupLayoutId,
    viewport_buffer: BufferId,
) -> Result<BindGroupId, String> {
    backend
        .create_bind_group(
            "mp-polygon-bg",
            bgl,
            &[BindGroupEntryDesc::Buffer {
                binding: 0,
                buffer: viewport_buffer,
                offset: 0,
                size: core::mem::size_of::<ViewportUniform>() as u64,
            }],
        )
        .map_err(|e| e.to_string())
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

fn alloc_buf(
    backend: &mut dyn GpuBackend,
    label: &str,
    usage: BufferUsage,
    min: u64,
) -> Result<(BufferId, u64), String> {
    let size = min.max(64).next_power_of_two();
    let buf = backend
        .create_buffer(&BufferDesc {
            label,
            size,
            usage: usage | BufferUsage::COPY_DST,
        })
        .map_err(|e| e.to_string())?;
    Ok((buf, size))
}
