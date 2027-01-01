use mp_core::Color;
use mp_render::{
    AsyncGpuBackend, BindGroupEntryDesc, BindGroupId, BufferDesc, BufferId, BufferUsage,
    CommandList, DepthStencilAttachmentDesc, FrameContext, GpuBackend, IndexFormat, LoadOp,
    RenderPassDesc, RenderPipeline, RenderTargetRef, SamplerId, StoreOp, TextureFormat, TextureId,
    Viewport,
};

use crate::camera::IDENTITY;
use crate::mesh::{Mesh3D, cube};
use crate::pipeline::Pipeline3D;
use crate::shader::DEFAULT_3D_SHADER;
use crate::textured::{DEFAULT_3D_TEXTURED_SHADER, Pipeline3DConfig, Texture3D};
use crate::uniforms::{DirectionalLight, ObjectUniform, SceneUniform};

const INITIAL_UNIFORM_SLOTS: u32 = 64;

/// Depth attachment load/store policy for a 3D render pass.
#[derive(Clone, Copy, Debug)]
pub struct DepthOps3D {
    /// Load.
    pub load: LoadOp<f32>,
    /// Store.
    pub store: StoreOp,
}

impl DepthOps3D {
    /// Clear discard constant.
    pub const CLEAR_DISCARD: Self = Self {
        load: LoadOp::Clear(crate::pipeline::DEPTH_CLEAR_VALUE),
        store: StoreOp::Discard,
    };
    /// Clear store constant.
    pub const CLEAR_STORE: Self = Self {
        load: LoadOp::Clear(crate::pipeline::DEPTH_CLEAR_VALUE),
        store: StoreOp::Store,
    };
    /// Load store constant.
    pub const LOAD_STORE: Self = Self {
        load: LoadOp::Load,
        store: StoreOp::Store,
    };
}

pub(super) struct DepthTarget {
    pub(super) id: TextureId,
    pub(super) size: (u32, u32),
}

/// Owns the 3D pipeline, dynamic uniform rings, mesh and a resize-aware depth buffer.
pub struct Renderer3D {
    pub(super) pipeline: Pipeline3D,
    pub(super) config: Pipeline3DConfig,
    pub(super) format: TextureFormat,
    pub(super) scene_buffer: BufferId,
    pub(super) object_buffer: BufferId,
    pub(super) scene_stride: u64,
    pub(super) object_stride: u64,
    uniform_cap: u32,
    pub(super) uniform_next: u32,
    scene_bind_group: BindGroupId,
    pub(super) object_bind_group: BindGroupId,
    deferred_buffers: Vec<BufferId>,
    deferred_bind_groups: Vec<BindGroupId>,
    pub(super) deferred_textures: Vec<TextureId>,
    default_texture: Option<Texture3D>,
    custom_texture: Option<(TextureId, SamplerId)>,
    texture_bind_group: Option<BindGroupId>,
    mesh: Mesh3D,
    scene: SceneUniform,
    object: ObjectUniform,
    pub(super) depth: Option<DepthTarget>,
    pub(super) msaa: crate::msaa::MsaaTarget3D,
    pub(super) shadow_atlas: crate::csm_pass::ShadowAtlas3D,
    pub(super) multi_draw: Option<crate::multi_draw_state::MultiDrawState>,
    pub(super) failed_depth: Option<(u32, u32)>,
    pub(super) failed_format: Option<TextureFormat>,
    pub(super) pending_depth_check: Option<(TextureId, (u32, u32))>,
    pub(super) last_truncated_shadow_casters: usize,
    pub(super) obj_offsets_overflow: Vec<u32>,
}

fn aligned_stride(size: usize, align: u64) -> u64 {
    let a = align.max(1);
    (size as u64).div_ceil(a) * a
}

fn alloc_uniform_buf(
    backend: &mut dyn GpuBackend,
    label: &str,
    size: u64,
) -> Result<BufferId, String> {
    backend
        .create_buffer(&BufferDesc {
            label,
            size,
            usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        })
        .map_err(|e| e.to_string())
}

fn create_uniform_bind_group(
    backend: &mut dyn GpuBackend,
    label: &str,
    layout: mp_render::BindGroupLayoutId,
    buffer: BufferId,
    size: u64,
) -> Result<BindGroupId, String> {
    backend
        .create_bind_group(
            label,
            layout,
            &[BindGroupEntryDesc::Buffer {
                binding: 0,
                buffer,
                offset: 0,
                size,
            }],
        )
        .map_err(|e| e.to_string())
}

impl Renderer3D {
    /// Default clear color constant.
    pub const DEFAULT_CLEAR_COLOR: Color = Color::rgb(0.15170372, 0.15170372, 0.24780053);

    /// Reset per-frame dynamic uniform rings and instance buffer append cursor.
    pub fn begin_frame(&mut self) {
        self.uniform_next = 0;
        self.last_truncated_shadow_casters = 0;
        if let Some(md) = self.multi_draw.as_mut() {
            md.lighting_next = 0;
            md.instance_next = 0;
        }
    }

    /// Number of single shadow casters skipped past [`crate::MAX_SINGLE_SHADOW_CASTERS`]
    /// during the most recent [`Self::draw_list_lit`] call.
    pub fn last_truncated_shadow_casters(&self) -> usize {
        self.last_truncated_shadow_casters
    }

    /// Whether the most recent depth-target allocation or validation failed.
    pub fn depth_failed(&self) -> bool {
        self.failed_depth.is_some()
    }

    /// The last target format whose rebuild failed, if any.
    pub fn failed_format(&self) -> Option<TextureFormat> {
        self.failed_format
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Create a renderer synchronously on native/headless hosts.
    ///
    /// On browser (`wasm32-unknown-unknown`) targets, use [`Self::new_async`] so WGSL
    /// compilation and pipeline validation run non-blockingly and are never bypassed.
    pub fn new(backend: &mut dyn GpuBackend, format: TextureFormat) -> Result<Self, String> {
        Self::create_sync(backend, format, Pipeline3DConfig::default())
    }

    /// Create and validate a renderer asynchronously for the given target format.
    ///
    /// Available on all targets including `wasm32-unknown-unknown` with full WGSL validation.
    pub async fn new_async<B: AsyncGpuBackend>(
        backend: &mut B,
        format: TextureFormat,
    ) -> Result<Self, String> {
        Self::create_async(backend, format, Pipeline3DConfig::default()).await
    }

    /// Create a renderer with optional texturing or alpha blending.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn with_config(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        Self::create_sync(backend, format, config)
    }

    /// Create a configured renderer asynchronously.
    pub async fn with_config_async<B: AsyncGpuBackend>(
        backend: &mut B,
        format: TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        Self::create_async(backend, format, config).await
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    fn create_sync(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        let shader = if config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline = Pipeline3D::new_with_config(backend, format, shader, config)?;
        Self::finish_create(backend, pipeline, format, config)
    }

    async fn create_async<B: AsyncGpuBackend>(
        backend: &mut B,
        format: TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        let shader = if config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline = Pipeline3D::new_with_config_async(backend, format, shader, config).await?;
        Self::finish_create(backend, pipeline, format, config)
    }

    fn finish_create(
        backend: &mut dyn GpuBackend,
        pipeline: Pipeline3D,
        format: TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        let align = u64::from(backend.limits().min_uniform_buffer_offset_alignment.max(1));
        let scene_stride = aligned_stride(core::mem::size_of::<SceneUniform>(), align);
        let object_stride = aligned_stride(core::mem::size_of::<ObjectUniform>(), align);
        let uniform_cap = INITIAL_UNIFORM_SLOTS;
        let scene_buffer = match alloc_uniform_buf(
            backend,
            "mp-3d-scene",
            scene_stride * u64::from(uniform_cap),
        ) {
            Ok(b) => b,
            Err(error) => {
                pipeline.destroy(backend);
                return Err(error);
            }
        };
        let object_buffer = match alloc_uniform_buf(
            backend,
            "mp-3d-object",
            object_stride * u64::from(uniform_cap),
        ) {
            Ok(b) => b,
            Err(error) => {
                backend.destroy_buffer(scene_buffer);
                pipeline.destroy(backend);
                return Err(error);
            }
        };
        let (scene_bind_group, object_bind_group) =
            match Self::bind_groups(backend, &pipeline, scene_buffer, object_buffer) {
                Ok(bgs) => bgs,
                Err(error) => {
                    backend.destroy_buffer(object_buffer);
                    backend.destroy_buffer(scene_buffer);
                    pipeline.destroy(backend);
                    return Err(error);
                }
            };
        let default_texture = if config.textured {
            Some(Texture3D::white_1x1(backend))
        } else {
            None
        };
        let texture_bind_group = match (pipeline.texture_layout, default_texture.as_ref()) {
            (Some(layout), Some(tex)) => {
                match Self::texture_bind_group(backend, layout, tex.id, tex.sampler) {
                    Ok(bg) => Some(bg),
                    Err(error) => {
                        if let Some(dt) = default_texture {
                            dt.destroy(backend);
                        }
                        backend.destroy_bind_group(scene_bind_group);
                        backend.destroy_bind_group(object_bind_group);
                        backend.destroy_buffer(object_buffer);
                        backend.destroy_buffer(scene_buffer);
                        pipeline.destroy(backend);
                        return Err(error);
                    }
                }
            }
            _ => None,
        };
        let (vertices, indices) = cube(1.0);
        let mesh = Mesh3D::from_raw(backend, &vertices, &indices);
        let scene = SceneUniform::new(
            &crate::camera::Camera3D::default(),
            1.0,
            &DirectionalLight::default(),
        );
        let object = ObjectUniform::new(IDENTITY, [0.8, 0.8, 0.8, 1.0], 32.0, 0.5);
        Ok(Self {
            pipeline,
            config,
            format,
            scene_buffer,
            object_buffer,
            scene_stride,
            object_stride,
            uniform_cap,
            uniform_next: 0,
            scene_bind_group,
            object_bind_group,
            deferred_buffers: Vec::new(),
            deferred_bind_groups: Vec::new(),
            deferred_textures: Vec::new(),
            default_texture,
            custom_texture: None,
            texture_bind_group,
            mesh,
            scene,
            object,
            depth: None,
            msaa: crate::msaa::MsaaTarget3D::new(config.sample_count),
            shadow_atlas: crate::csm_pass::ShadowAtlas3D::default(),
            multi_draw: None,
            failed_depth: None,
            failed_format: None,
            pending_depth_check: None,
            last_truncated_shadow_casters: 0,
            obj_offsets_overflow: Vec::new(),
        })
    }

    fn texture_bind_group(
        backend: &mut dyn GpuBackend,
        layout: mp_render::BindGroupLayoutId,
        texture: TextureId,
        sampler: SamplerId,
    ) -> Result<BindGroupId, String> {
        backend
            .create_bind_group(
                "mp-3d-texture-bind-group",
                layout,
                &[
                    BindGroupEntryDesc::Texture {
                        binding: 0,
                        texture,
                    },
                    BindGroupEntryDesc::Sampler {
                        binding: 1,
                        sampler,
                    },
                ],
            )
            .map_err(|e| e.to_string())
    }

    /// Bind a custom base-color texture (requires `config.textured == true`).
    pub fn set_texture(&mut self, backend: &mut dyn GpuBackend, texture: &Texture3D) {
        self.set_texture_id(backend, texture.id, texture.sampler);
    }

    /// Bind a custom base-color texture handle (requires `config.textured == true`).
    pub fn set_texture_id(
        &mut self,
        backend: &mut dyn GpuBackend,
        texture: TextureId,
        sampler: SamplerId,
    ) {
        if let Some(old) = self.texture_bind_group.take() {
            if self.uniform_next > 0 {
                self.deferred_bind_groups.push(old);
            } else {
                backend.destroy_bind_group(old);
            }
        }
        if let Some(layout) = self.pipeline.texture_layout {
            self.custom_texture = Some((texture, sampler));
            self.texture_bind_group = Self::texture_bind_group(backend, layout, texture, sampler)
                .inspect_err(|e| log::error!("3D texture bind group: {e}"))
                .ok();
        } else {
            self.custom_texture = None;
        }
    }

    pub(super) fn sample_count(&self) -> u32 {
        self.config.sample_count
    }

    fn bind_groups(
        backend: &mut dyn GpuBackend,
        pipeline: &Pipeline3D,
        scene_buffer: BufferId,
        object_buffer: BufferId,
    ) -> Result<(BindGroupId, BindGroupId), String> {
        let scene_bg = create_uniform_bind_group(
            backend,
            "mp-3d-scene-bind-group",
            pipeline.scene_layout,
            scene_buffer,
            core::mem::size_of::<SceneUniform>() as u64,
        )?;
        let object_bg = match create_uniform_bind_group(
            backend,
            "mp-3d-object-bind-group",
            pipeline.object_layout,
            object_buffer,
            core::mem::size_of::<ObjectUniform>() as u64,
        ) {
            Ok(bg) => bg,
            Err(error) => {
                backend.destroy_bind_group(scene_bg);
                return Err(error);
            }
        };
        Ok((scene_bg, object_bg))
    }

    /// Destroy any buffers and bind groups superseded during prior frames or mesh uploads.
    pub fn flush_deferred_resources(&mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        if let Some(md) = self.multi_draw.as_mut() {
            md.flush_deferred(backend);
        }
    }

    pub(super) fn retire_depth_texture(&mut self, backend: &mut dyn GpuBackend, id: TextureId) {
        if self.uniform_next > 0 {
            self.deferred_textures.push(id);
        } else {
            backend.destroy_texture(id);
        }
    }

    pub(super) fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        self.mesh.flush_retired(backend);
        self.msaa.flush_deferred(backend);
        for bg in self.deferred_bind_groups.drain(..) {
            backend.destroy_bind_group(bg);
        }
        for buf in self.deferred_buffers.drain(..) {
            backend.destroy_buffer(buf);
        }
        for tex in self.deferred_textures.drain(..) {
            backend.destroy_texture(tex);
        }
    }

    fn grow_uniform_ring(&mut self, backend: &mut dyn GpuBackend, min_slots: u32) {
        let cap = min_slots
            .next_power_of_two()
            .max(self.uniform_cap.saturating_mul(2))
            .max(INITIAL_UNIFORM_SLOTS);
        let scene_buf =
            alloc_uniform_buf(backend, "mp-3d-scene", self.scene_stride * u64::from(cap))
                .expect("3D scene uniform ring growth");
        let object_buf =
            alloc_uniform_buf(backend, "mp-3d-object", self.object_stride * u64::from(cap))
                .expect("3D object uniform ring growth");
        let (scene_bg, object_bg) =
            Self::bind_groups(backend, &self.pipeline, scene_buf, object_buf)
                .expect("3D uniform bind group rebuild");
        self.deferred_buffers
            .push(core::mem::replace(&mut self.scene_buffer, scene_buf));
        self.deferred_buffers
            .push(core::mem::replace(&mut self.object_buffer, object_buf));
        self.deferred_bind_groups
            .push(core::mem::replace(&mut self.scene_bind_group, scene_bg));
        self.deferred_bind_groups
            .push(core::mem::replace(&mut self.object_bind_group, object_bg));
        self.uniform_cap = cap;
        self.uniform_next = 0;
    }

    pub(super) fn reserve_uniform_slots(&mut self, backend: &mut dyn GpuBackend, extra: usize) {
        let extra_u32 = u32::try_from(extra).expect("uniform slot count overflow");
        let needed = self.uniform_next.saturating_add(extra_u32);
        if needed <= self.uniform_cap {
            return;
        }
        self.grow_uniform_ring(backend, extra_u32);
    }

    pub(super) fn alloc_uniform_slot(&mut self, backend: &mut dyn GpuBackend) -> u32 {
        if self.uniform_next >= self.uniform_cap {
            let next_cap = self.uniform_cap.saturating_mul(2);
            self.grow_uniform_ring(backend, next_cap);
        }
        let slot = self.uniform_next;
        self.uniform_next += 1;
        slot
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format.
    pub fn rebuild_for_format(
        &mut self,
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        let shader = if self.config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline = match Pipeline3D::new_with_config(backend, format, shader, self.config) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                self.failed_format = Some(format);
                return Err(error);
            }
        };
        self.install_pipeline(backend, pipeline, format)
    }

    /// Build and validate a candidate pipeline and bindings before replacing
    /// live state. A rejected format keeps the previous pipeline, uniforms,
    /// depth buffer, and texture bindings intact.
    pub async fn rebuild_for_format_async<B: AsyncGpuBackend>(
        &mut self,
        backend: &mut B,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        let shader = if self.config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline =
            match Pipeline3D::new_with_config_async(backend, format, shader, self.config).await {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    self.failed_format = Some(format);
                    return Err(error);
                }
            };
        self.install_pipeline(backend, pipeline, format)
    }

    fn install_pipeline(
        &mut self,
        backend: &mut dyn GpuBackend,
        pipeline: Pipeline3D,
        format: TextureFormat,
    ) -> Result<(), String> {
        let (scene_bind_group, object_bind_group) =
            match Self::bind_groups(backend, &pipeline, self.scene_buffer, self.object_buffer) {
                Ok(bgs) => bgs,
                Err(error) => {
                    pipeline.destroy(backend);
                    self.failed_format = Some(format);
                    return Err(error);
                }
            };
        let mut clear_custom_texture = false;
        let texture_bind_group = match pipeline.texture_layout {
            Some(layout) => {
                let pair = self
                    .custom_texture
                    .or_else(|| self.default_texture.as_ref().map(|t| (t.id, t.sampler)));
                if let Some((tex, sampler)) = pair {
                    match Self::texture_bind_group(backend, layout, tex, sampler) {
                        Ok(bg) => Some(bg),
                        Err(error) => {
                            backend.destroy_bind_group(object_bind_group);
                            backend.destroy_bind_group(scene_bind_group);
                            pipeline.destroy(backend);
                            self.failed_format = Some(format);
                            return Err(error);
                        }
                    }
                } else {
                    None
                }
            }
            None => {
                clear_custom_texture = true;
                None
            }
        };
        let old_scene_bg = core::mem::replace(&mut self.scene_bind_group, scene_bind_group);
        let old_object_bg = core::mem::replace(&mut self.object_bind_group, object_bind_group);
        backend.destroy_bind_group(old_scene_bg);
        backend.destroy_bind_group(old_object_bg);
        if let Some(old_tex_bg) = self.texture_bind_group.take() {
            backend.destroy_bind_group(old_tex_bg);
        }
        self.texture_bind_group = texture_bind_group;
        if clear_custom_texture {
            self.custom_texture = None;
        }
        let old_pipeline = core::mem::replace(&mut self.pipeline, pipeline);
        old_pipeline.destroy(backend);
        if let Some(md) = self.multi_draw.as_mut() {
            md.rebuild_for_format(backend, format);
        }
        self.msaa.reset_format(backend);
        self.format = format;
        self.failed_format = None;
        Ok(())
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Pipeline identifier.
    pub fn pipeline_id(&self) -> mp_render::PipelineId {
        self.pipeline.pipeline_id()
    }

    /// Depth texture identifier.
    pub fn depth_texture_id(&self) -> Option<TextureId> {
        self.depth.as_ref().map(|d| d.id)
    }

    /// Depth size.
    pub fn depth_size(&self) -> Option<(u32, u32)> {
        self.depth.as_ref().map(|d| d.size)
    }

    /// Mesh.
    pub fn mesh(&self) -> &Mesh3D {
        &self.mesh
    }

    /// Set mesh, deferring destruction of the previous mesh buffers until the next frame reset.
    pub fn set_mesh(&mut self, _backend: &mut dyn GpuBackend, mesh: Mesh3D) {
        let old = core::mem::replace(&mut self.mesh, mesh);
        old.drain_into(&mut self.deferred_buffers);
    }

    /// Replace mesh.
    pub fn replace_mesh(&mut self, mesh: Mesh3D) -> Mesh3D {
        core::mem::replace(&mut self.mesh, mesh)
    }

    /// Set scene uniform.
    pub fn set_scene_uniform(&mut self, scene: SceneUniform) {
        self.scene = scene;
    }

    /// Set object uniform.
    pub fn set_object_uniform(&mut self, object: ObjectUniform) {
        self.object = object;
    }

    /// Scene uniform.
    pub fn scene_uniform(&self) -> &SceneUniform {
        &self.scene
    }

    /// Object uniform.
    pub fn object_uniform(&self) -> &ObjectUniform {
        &self.object
    }

    /// Record uniform uploads and draw the mesh with a cleared depth buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        color_load: LoadOp<Color>,
    ) {
        self.draw_frame_over(
            backend,
            cmd,
            target,
            width,
            height,
            color_load,
            DepthOps3D::CLEAR_DISCARD,
        );
    }

    /// Record uniform uploads and draw the mesh with explicit color and depth ops.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame_over(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        color_load: LoadOp<Color>,
        depth_ops: DepthOps3D,
    ) {
        self.draw_frame_in_viewport(
            backend, cmd, target, width, height, None, color_load, depth_ops,
        );
    }

    /// Record uniform uploads and draw the mesh into an optional sub-viewport.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame_in_viewport(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        viewport: Option<Viewport>,
        color_load: LoadOp<Color>,
        depth_ops: DepthOps3D,
    ) {
        if self.uniform_next == 0
            && (!self.deferred_buffers.is_empty()
                || !self.deferred_bind_groups.is_empty()
                || !self.deferred_textures.is_empty())
        {
            self.flush_deferred(backend);
        }
        self.poll_depth_check(backend);
        let failed = self.failed_depth == Some((width.max(1), height.max(1)));
        if failed
            || self
                .ensure_depth(backend, width, height)
                .inspect_err(|e| log::error!("3D depth: {e}"))
                .is_err()
            || self.depth.is_none()
        {
            if self.depth_failed() {
                backend.mark_depth_failed();
            }
            if let LoadOp::Clear(color) = color_load {
                cmd.clear_color(target, color);
            }
            return;
        }
        let slot = self.alloc_uniform_slot(backend);
        let scene_offset = u64::from(slot) * self.scene_stride;
        let object_offset = u64::from(slot) * self.object_stride;
        let mut scene = self.scene;
        scene.light_dir[3] = if self.format.needs_srgb_encode() {
            1.0
        } else {
            0.0
        };
        cmd.upload_buffer(self.scene_buffer, scene_offset, bytemuck::bytes_of(&scene));
        cmd.upload_buffer(
            self.object_buffer,
            object_offset,
            bytemuck::bytes_of(&self.object),
        );
        if let Err(error) = self.msaa.ensure(backend, width, height, self.format) {
            log::error!("3D MSAA target: {error}");
            if let LoadOp::Clear(color) = color_load {
                cmd.clear_color(target, color);
            }
            return;
        }
        let msaa_guard = match self
            .msaa
            .begin_pass_attachment(backend, cmd, target, color_load)
        {
            Ok(g) => g,
            Err(error) => {
                log::error!("3D MSAA load preserve: {error}");
                if let LoadOp::Clear(color) = color_load {
                    cmd.clear_color(target, color);
                }
                return;
            }
        };
        let Some(depth) = self.depth.as_ref() else {
            return;
        };
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-3d-pass",
            color: Some(msaa_guard.attachment),
            depth_stencil: Some(DepthStencilAttachmentDesc {
                texture: depth.id,
                depth_load: Some(depth_ops.load),
                depth_store: Some(depth_ops.store),
                stencil_load: None,
                stencil_store: None,
            }),
        });
        if let Some(vp) = viewport {
            pass.set_viewport(vp);
        }
        pass.set_pipeline(self.pipeline.pipeline_id());
        pass.set_bind_group(0, self.scene_bind_group, &[scene_offset as u32]);
        pass.set_bind_group(1, self.object_bind_group, &[object_offset as u32]);
        if let Some(tex_bg) = self.texture_bind_group {
            pass.set_bind_group(2, tex_bg, &[]);
        }
        let vbytes =
            u64::from(self.mesh.vertex_count) * core::mem::size_of::<crate::Vertex3D>() as u64;
        let ibytes = u64::from(self.mesh.index_count) * core::mem::size_of::<u32>() as u64;
        pass.set_vertex_buffer(0, self.mesh.vertex_buffer, 0, vbytes);
        pass.set_index_buffer(self.mesh.index_buffer, 0, ibytes, IndexFormat::Uint32);
        pass.draw_indexed(0..self.mesh.index_count, 0, 0..1);
        drop(pass);
        self.msaa.finish_load_composite(backend, cmd, msaa_guard);
    }

    /// Destroy.
    pub fn destroy(mut self, backend: &mut dyn GpuBackend) {
        if let Some(md) = self.multi_draw.take() {
            md.destroy(backend);
        }
        self.flush_deferred(backend);
        if let Some(bg) = self.texture_bind_group.take() {
            backend.destroy_bind_group(bg);
        }
        if let Some(tex) = self.default_texture.take() {
            tex.destroy(backend);
        }
        backend.destroy_bind_group(self.object_bind_group);
        backend.destroy_bind_group(self.scene_bind_group);
        backend.destroy_buffer(self.object_buffer);
        backend.destroy_buffer(self.scene_buffer);
        self.shadow_atlas.destroy(backend);
        self.msaa.destroy(backend);
        if let Some(depth) = self.depth.take() {
            backend.destroy_texture(depth.id);
        }
        self.mesh.destroy(backend);
        self.pipeline.destroy(backend);
    }
}

impl RenderPipeline for Renderer3D {
    fn clears_color(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "mp-render-3d"
    }

    fn draw(&mut self, frame: &mut FrameContext<'_>) {
        if self.format() != frame.format {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            {
                self.failed_format = Some(frame.format);
                log::error!(
                    "Synchronous 3D format rebuild is unsupported in browsers; \
                     browser hosts must await Renderer3D::rebuild_for_format_async \
                     before drawing to {:?}",
                    frame.format
                );
                return;
            }
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            {
                if self.failed_format == Some(frame.format) {
                    if frame.clear_this_pass {
                        frame.cmd.clear_color(frame.target, frame.clear_color);
                    }
                    return;
                }
                if let Err(error) = self.rebuild_for_format(frame.backend, frame.format) {
                    log::error!("3D format rebuild: {error}");
                    if frame.clear_this_pass {
                        frame.cmd.clear_color(frame.target, frame.clear_color);
                    }
                    return;
                }
            }
        }
        let load = if frame.clear_this_pass {
            LoadOp::Clear(frame.clear_color)
        } else {
            LoadOp::Load
        };
        self.begin_frame();
        self.draw_frame(
            frame.backend,
            frame.cmd,
            frame.target,
            frame.width,
            frame.height,
            load,
        );
    }
}

#[test]
fn matching_draw_keeps_pipeline_and_depth() {
    let mut h = mp_render_2d::HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(h.backend_mut(), 32, 32).unwrap();
    let pipeline = r.pipeline_id();
    let depth = r.depth_texture_id().unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw(&mut FrameContext {
            backend,
            cmd,
            target,
            format: TextureFormat::Rgba8UnormSrgb,
            width: 32,
            height: 32,
            clear_this_pass: false,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.pipeline_id(), pipeline);
    assert_eq!(r.depth_texture_id(), Some(depth));
    assert!(r.pending_depth_check.is_none());
    r.destroy(h.backend_mut());
}

#[test]
fn failed_format_latches_and_clears_on_valid_format() {
    let mut h = mp_render_2d::HeadlessRenderer::new(16, 16).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    r.failed_format = Some(TextureFormat::Bgra8UnormSrgb);
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw(&mut FrameContext {
            backend,
            cmd,
            target,
            format: TextureFormat::Bgra8UnormSrgb,
            width: 16,
            height: 16,
            clear_this_pass: true,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.failed_format, Some(TextureFormat::Bgra8UnormSrgb));
    assert_eq!(r.format(), TextureFormat::Rgba8UnormSrgb);
    assert!(
        r.rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8Unorm)
            .is_ok()
    );
    assert!(r.failed_format.is_none());
    r.destroy(h.backend_mut());
}
