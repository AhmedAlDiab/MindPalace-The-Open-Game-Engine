//! Format-keyed GPU pipeline cache for custom `Material2d` fragment shaders.

use std::collections::BTreeMap;

use mp_render::{
    AsyncGpuBackend, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BindingType, BlendModeDesc, BufferDesc, BufferId, BufferUsage, ColorAttachmentDesc,
    ColorWriteMask, CommandList, CullMode, GpuBackend, PipelineDesc, PipelineId, RenderPassDesc,
    RenderTargetRef, ShaderStage, TextureFormat, Viewport,
};

use crate::material::{MaterialUniform, validate_material_wgsl_async};
use crate::pipeline::{CameraView, ViewportRect, ViewportUniform};

/// Per-draw quad transform/tint uniform matching `MaterialQuad` in WGSL (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialQuadUniform {
    /// Center size.
    pub center_size: [f32; 4],
    /// Color.
    pub color: [f32; 4],
    /// Rotation.
    pub rot: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<MaterialQuadUniform>() == 48);

struct MaterialUniformGen {
    viewport: BufferId,
    material: BufferId,
    quad: BufferId,
    bind_group: BindGroupId,
}

impl MaterialUniformGen {
    fn new(
        backend: &mut dyn GpuBackend,
        bgl: BindGroupLayoutId,
        stride: u64,
        capacity: u32,
    ) -> Result<Self, String> {
        let size = stride * u64::from(capacity);
        let mk_buf = |b: &mut dyn GpuBackend, label| {
            b.create_buffer(&BufferDesc {
                label,
                size,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())
        };
        let viewport = mk_buf(backend, "mp-mat-viewport")?;
        let material = match mk_buf(backend, "mp-mat-params") {
            Ok(b) => b,
            Err(error) => {
                backend.destroy_buffer(viewport);
                return Err(error);
            }
        };
        let quad = match mk_buf(backend, "mp-mat-quad") {
            Ok(b) => b,
            Err(error) => {
                backend.destroy_buffer(material);
                backend.destroy_buffer(viewport);
                return Err(error);
            }
        };
        let bind_group = match make_uniform_bind_group(backend, bgl, viewport, material, quad) {
            Ok(bg) => bg,
            Err(error) => {
                backend.destroy_buffer(quad);
                backend.destroy_buffer(material);
                backend.destroy_buffer(viewport);
                return Err(error);
            }
        };
        Ok(Self {
            viewport,
            material,
            quad,
            bind_group,
        })
    }

    fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_bind_group(self.bind_group);
        backend.destroy_buffer(self.viewport);
        backend.destroy_buffer(self.material);
        backend.destroy_buffer(self.quad);
    }
}

/// Compiled custom 2D material pipeline retaining its source for format rebuilds.
pub struct Material2dPipeline {
    source: String,
    pipeline: PipelineId,
    bgl: BindGroupLayoutId,
    current: MaterialUniformGen,
    stride: u64,
    capacity: u32,
    next: u32,
    format: TextureFormat,
    deferred_gens: Vec<MaterialUniformGen>,
}

impl Material2dPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Compile.
    pub fn compile(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
        user_src: &str,
    ) -> Result<Self, String> {
        pollster::block_on(Self::compile_async(backend, format, user_src))
    }

    /// Compile the material and validate its initial uniform bindings.
    pub async fn compile_async(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
        user_src: &str,
    ) -> Result<Self, String> {
        let wrapped = validate_material_wgsl_async(backend, user_src).await?;
        let (pipeline, bgl) = build_pipeline_async(backend, format, &wrapped).await?;
        let stride = align_up(
            core::mem::size_of::<MaterialUniform>() as u64,
            u64::from(backend.limits().min_uniform_buffer_offset_alignment),
        );
        let current = match MaterialUniformGen::new(backend, bgl, stride, 64) {
            Ok(uniform_gen) => uniform_gen,
            Err(error) => {
                backend.destroy_pipeline(pipeline);
                backend.destroy_bind_group_layout(bgl);
                return Err(error);
            }
        };
        Ok(Self {
            source: user_src.to_owned(),
            pipeline,
            bgl,
            current,
            stride,
            capacity: 64,
            next: 0,
            format,
            deferred_gens: Vec::new(),
        })
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Source.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Begin frame.
    pub fn begin_frame(&mut self) {
        self.next = 0;
    }

    /// Flush deferred.
    pub fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        for gen_old in self.deferred_gens.drain(..) {
            gen_old.destroy(backend);
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Record quad.
    pub fn record_quad(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        quad: MaterialQuadUniform,
        params: MaterialUniform,
    ) {
        if self.next == 0 && !self.deferred_gens.is_empty() {
            self.flush_deferred(backend);
        }
        if viewport.is_some_and(|r| {
            !r.x.is_finite()
                || !r.y.is_finite()
                || !r.width.is_finite()
                || !r.height.is_finite()
                || r.width <= 0.0
                || r.height <= 0.0
        }) {
            return;
        }
        let mut vp = ViewportUniform::new(canvas, camera);
        vp.params[3] = if self.format.needs_srgb_encode() {
            1.0
        } else {
            0.0
        };
        let offset = match self.alloc_slot(backend) {
            Ok(offset) => offset,
            Err(error) => {
                log::error!("material uniform ring growth failed: {error}");
                return;
            }
        };
        let Ok(offset_u32) = u32::try_from(offset) else {
            log::error!("material uniform offset overflow: {offset}");
            return;
        };
        cmd.upload_buffer(self.current.viewport, offset, bytemuck::bytes_of(&vp));
        cmd.upload_buffer(self.current.material, offset, bytemuck::bytes_of(&params));
        cmd.upload_buffer(self.current.quad, offset, bytemuck::bytes_of(&quad));
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-mat-pass",
            color: Some(ColorAttachmentDesc::load(target)),
            depth_stencil: None,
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
        pass.set_pipeline(self.pipeline);
        let offsets = [offset_u32; 3];
        pass.set_bind_group(0, self.current.bind_group, &offsets);
        pass.draw(0..6, 0..1);
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format.
    pub fn rebuild_for_format(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(backend, format))
    }

    /// Rebuild for format async.
    pub async fn rebuild_for_format_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        self.flush_deferred(backend);
        let wrapped = validate_material_wgsl_async(backend, &self.source).await?;
        let (pipeline, bgl) = build_pipeline_async(backend, format, &wrapped).await?;
        let bind_group = match make_uniform_bind_group(
            backend,
            bgl,
            self.current.viewport,
            self.current.material,
            self.current.quad,
        ) {
            Ok(bg) => bg,
            Err(error) => {
                backend.destroy_pipeline(pipeline);
                backend.destroy_bind_group_layout(bgl);
                return Err(error);
            }
        };
        backend.destroy_bind_group(self.current.bind_group);
        backend.destroy_pipeline(self.pipeline);
        backend.destroy_bind_group_layout(self.bgl);
        self.current.bind_group = bind_group;
        self.pipeline = pipeline;
        self.bgl = bgl;
        self.format = format;
        Ok(())
    }

    /// Destroy.
    pub fn destroy(mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        self.current.destroy(backend);
        backend.destroy_pipeline(self.pipeline);
        backend.destroy_bind_group_layout(self.bgl);
    }

    fn alloc_slot(&mut self, backend: &mut dyn GpuBackend) -> Result<u64, String> {
        if self.next >= self.capacity {
            let capacity = self.capacity.saturating_mul(2).max(64);
            let next_gen = MaterialUniformGen::new(backend, self.bgl, self.stride, capacity)?;
            let old = core::mem::replace(&mut self.current, next_gen);
            self.deferred_gens.push(old);
            self.capacity = capacity;
            self.next = 0;
        }
        let offset = u64::from(self.next) * self.stride;
        self.next += 1;
        Ok(offset)
    }
}

/// Cache of custom `Material2d` pipelines keyed by normalized shader path/name.
pub struct Material2dCache {
    format: TextureFormat,
    pipelines: BTreeMap<String, Material2dPipeline>,
}

impl Material2dCache {
    /// Create a new instance.
    pub fn new(format: TextureFormat) -> Self {
        Self {
            format,
            pipelines: BTreeMap::new(),
        }
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Get.
    pub fn get(&self, key: &str) -> Option<&Material2dPipeline> {
        self.pipelines.get(key)
    }

    /// Get mut.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Material2dPipeline> {
        self.pipelines.get_mut(key)
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.pipelines.len()
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.pipelines.is_empty()
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Load or reload.
    pub fn load_or_reload(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        key: &str,
        user_src: &str,
    ) -> Result<(), String> {
        pollster::block_on(self.load_or_reload_async(backend, key, user_src))
    }

    /// Load or reload async.
    pub async fn load_or_reload_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        key: &str,
        user_src: &str,
    ) -> Result<(), String> {
        let compiled = Material2dPipeline::compile_async(backend, self.format, user_src).await?;
        if let Some(old) = self.pipelines.insert(key.to_owned(), compiled) {
            old.destroy(backend);
        }
        Ok(())
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format.
    pub fn rebuild_for_format(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(backend, format))
    }

    /// Rebuild for format async.
    pub async fn rebuild_for_format_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        for pipe in self.pipelines.values_mut() {
            pipe.rebuild_for_format_async(backend, format).await?;
        }
        self.format = format;
        Ok(())
    }

    /// Begin frame.
    pub fn begin_frame(&mut self) {
        for pipe in self.pipelines.values_mut() {
            pipe.begin_frame();
        }
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        for pipe in self.pipelines.into_values() {
            pipe.destroy(backend);
        }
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
    backend: &mut dyn GpuBackend,
    bgl: BindGroupLayoutId,
    viewport: BufferId,
    material: BufferId,
    quad: BufferId,
) -> Result<BindGroupId, String> {
    backend
        .create_bind_group(
            "mp-mat-bg",
            bgl,
            &[
                BindGroupEntryDesc::Buffer {
                    binding: 0,
                    buffer: viewport,
                    offset: 0,
                    size: core::mem::size_of::<ViewportUniform>() as u64,
                },
                BindGroupEntryDesc::Buffer {
                    binding: 1,
                    buffer: material,
                    offset: 0,
                    size: core::mem::size_of::<MaterialUniform>() as u64,
                },
                BindGroupEntryDesc::Buffer {
                    binding: 2,
                    buffer: quad,
                    offset: 0,
                    size: core::mem::size_of::<MaterialQuadUniform>() as u64,
                },
            ],
        )
        .map_err(|e| e.to_string())
}

async fn build_pipeline_async(
    backend: &mut impl AsyncGpuBackend,
    format: TextureFormat,
    wrapped_wgsl: &str,
) -> Result<(PipelineId, BindGroupLayoutId), String> {
    let bgl = backend
        .create_bind_group_layout(
            "mp-mat-bgl",
            &[
                BindGroupLayoutEntryDesc {
                    binding: 0,
                    visibility: ShaderStage::VERTEX_FRAGMENT,
                    ty: BindingType::UniformBuffer {
                        has_dynamic_offset: true,
                        min_binding_size: core::mem::size_of::<ViewportUniform>() as u64,
                    },
                },
                BindGroupLayoutEntryDesc {
                    binding: 1,
                    visibility: ShaderStage::FRAGMENT,
                    ty: BindingType::UniformBuffer {
                        has_dynamic_offset: true,
                        min_binding_size: core::mem::size_of::<MaterialUniform>() as u64,
                    },
                },
                BindGroupLayoutEntryDesc {
                    binding: 2,
                    visibility: ShaderStage::VERTEX,
                    ty: BindingType::UniformBuffer {
                        has_dynamic_offset: true,
                        min_binding_size: core::mem::size_of::<MaterialQuadUniform>() as u64,
                    },
                },
            ],
        )
        .map_err(|e| e.to_string())?;
    let layouts = [bgl];
    let pipeline = backend
        .create_pipeline_checked_async(&PipelineDesc {
            label: "mp-mat-pipeline",
            wgsl: wrapped_wgsl,
            vertex_entry: "vs_main",
            fragment_entry: Some("fs_main"),
            bind_group_layouts: &layouts,
            vertex_buffers: &[],
            color_format: Some(format),
            blend: Some(BlendModeDesc::Alpha),
            color_write_mask: ColorWriteMask::ALL,
            cull_mode: CullMode::None,
            depth_stencil: None,
            sample_count: 1,
        })
        .await
        .map_err(|e| {
            backend.destroy_bind_group_layout(bgl);
            e.to_string()
        })?;
    Ok((pipeline, bgl))
}
