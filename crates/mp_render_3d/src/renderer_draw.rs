//! Multi-draw, instancing, and data-driven material recording for [`Renderer3D`].

use mp_core::Color;
use mp_render::{
    BufferId, CommandList, DepthStencilAttachmentDesc, GpuBackend, LoadOp, PipelineId,
    RenderPassDesc, RenderTargetRef, TextureId, Viewport,
};

use crate::camera::Camera3D;
use crate::draw_list::{DrawEntryKind, DrawList3D};
use crate::material::{InstanceData3D, MaterialDesc3D, MaterialId, PassKind3D, PipelineKey};
use crate::multi_draw_helpers::{bind_mesh, select_pipe_and_mat};
use crate::multi_draw_state::{LIGHTING_UNIFORM_BYTES, MultiDrawState};
use crate::renderer::{DepthOps3D, Renderer3D};
use crate::uniforms::{DirectionalLight, SceneUniform};

fn mat_pass_meta(md: &MultiDrawState, mat_id: MaterialId) -> (PassKind3D, bool) {
    md.get_material(mat_id)
        .map(|m| (m.desc.pass, m.desc.double_sided))
        .unwrap_or((PassKind3D::Opaque, false))
}

impl Renderer3D {
    pub(crate) fn ensure_multi_draw(&mut self, backend: &mut dyn GpuBackend) -> Result<(), String> {
        if self.multi_draw.is_none() {
            self.multi_draw = Some(MultiDrawState::new(
                backend,
                self.format,
                self.scene_buffer,
            )?);
        }
        Ok(())
    }

    /// Create material.
    pub fn create_material(
        &mut self,
        backend: &mut dyn GpuBackend,
        desc: MaterialDesc3D,
    ) -> Result<MaterialId, String> {
        self.ensure_multi_draw(backend)?;
        self.multi_draw
            .as_mut()
            .unwrap()
            .create_material(backend, desc)
    }

    /// Update material.
    pub fn update_material(
        &mut self,
        backend: &mut dyn GpuBackend,
        id: MaterialId,
        desc: MaterialDesc3D,
    ) -> Result<(), String> {
        self.ensure_multi_draw(backend)?;
        self.multi_draw
            .as_mut()
            .unwrap()
            .update_material(backend, id, desc)
    }

    /// Destroy material.
    pub fn destroy_material(&mut self, backend: &mut dyn GpuBackend, id: MaterialId) {
        if let Some(md) = self.multi_draw.as_mut() {
            md.destroy_material(backend, id);
        }
    }

    /// Default material identifier.
    pub fn default_material_id(
        &mut self,
        backend: &mut dyn GpuBackend,
    ) -> Result<MaterialId, String> {
        self.ensure_multi_draw(backend)?;
        Ok(self.multi_draw.as_ref().unwrap().default_material)
    }

    /// Sort and record a [`DrawList3D`] across `Opaque -> AlphaMask -> Transparent`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_list(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        camera: &Camera3D,
        light: &DirectionalLight,
        draw_list: &mut DrawList3D,
        color_load: LoadOp<Color>,
        depth_ops: DepthOps3D,
    ) {
        let zero_lighting = [0_u8; LIGHTING_UNIFORM_BYTES];
        self.draw_list_in_viewport(
            backend,
            cmd,
            target,
            width,
            height,
            None,
            camera,
            light,
            &zero_lighting,
            None,
            None,
            draw_list,
            color_load,
            depth_ops,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_list_in_viewport(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        viewport: Option<Viewport>,
        camera: &Camera3D,
        light: &DirectionalLight,
        lighting_bytes: &[u8],
        shadow_tex_override: Option<TextureId>,
        pre_uploaded_instances: Option<(BufferId, u64)>,
        draw_list: &mut DrawList3D,
        color_load: LoadOp<Color>,
        depth_ops: DepthOps3D,
    ) {
        if self.ensure_multi_draw(backend).is_err() {
            return;
        }
        if self.uniform_next == 0 {
            self.flush_deferred(backend);
        }
        self.poll_depth_check(backend);
        let (w, h) = (width.max(1), height.max(1));
        if self.failed_depth == Some((w, h))
            || self.ensure_depth(backend, w, h).is_err()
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
        if self.msaa.ensure(backend, w, h, self.format).is_err() {
            if let LoadOp::Clear(color) = color_load {
                cmd.clear_color(target, color);
            }
            return;
        }

        // Pre-reserve 1 (scene) + item_count (objects) so buffers never grow mid-pass.
        let item_count = draw_list.items().len();
        self.reserve_uniform_slots(backend, 1usize.saturating_add(item_count));

        let aspect = viewport
            .map(|v| v.width / v.height.max(1.0))
            .unwrap_or(w as f32 / h as f32);
        let mut scene_uniform = SceneUniform::new(camera, aspect, light);
        scene_uniform.light_dir[3] = if self.format.needs_srgb_encode() {
            1.0
        } else {
            0.0
        };
        let scene_offset = u64::from(self.alloc_uniform_slot(backend)) * self.scene_stride;
        let sb = bytemuck::bytes_of(&scene_uniform);
        cmd.upload_buffer(self.scene_buffer, scene_offset, sb);
        let (object_layout, sample_count) = (self.pipeline.object_layout, self.config.sample_count);
        let scene_buf = self.scene_buffer;
        let mut md = self.multi_draw.take().unwrap();
        if md.lighting_next == 0 && md.instance_next == 0 {
            md.flush_deferred(backend);
        }

        draw_list.sort_for_camera(camera, |mat_id| mat_pass_meta(&md, mat_id));

        let shadow_tex = shadow_tex_override.unwrap_or(md.dummy_shadow_tex);
        let lighting_slot = md.alloc_lighting_slot(backend, scene_buf, shadow_tex);
        let lighting_offset = u64::from(lighting_slot) * md.lighting_stride;
        cmd.upload_buffer(md.lighting_buffer, lighting_offset, lighting_bytes);

        for entry in draw_list.sorted_entries() {
            let (mat_id, instanced) = match entry.kind {
                DrawEntryKind::Single(i) => (draw_list.items()[i as usize].material, false),
                DrawEntryKind::Instanced(i) => {
                    (draw_list.instanced_batches()[i as usize].material, true)
                }
            };
            let (pass, double_sided) = mat_pass_meta(&md, mat_id);
            let key = PipelineKey {
                pass,
                instanced,
                double_sided,
            };
            if let Err(err) = md.ensure_lit_pipeline(backend, object_layout, sample_count, key) {
                log::error!("3D lit pipeline (instanced={instanced}): {err}");
            }
        }

        let inst_slice = draw_list.instance_data();
        let (inst_buf, inst_base_offset) = if let Some((buf, off)) = pre_uploaded_instances {
            (Some(buf), off)
        } else if !inst_slice.is_empty() {
            let (buf, off) = md.alloc_instances(backend, inst_slice.len() as u32);
            cmd.upload_buffer(buf, off, bytemuck::cast_slice(inst_slice));
            (Some(buf), off)
        } else {
            (None, 0)
        };

        let mut obj_offsets_inline = [0_u32; 64];
        self.obj_offsets_overflow.clear();
        let use_inline = item_count <= obj_offsets_inline.len();
        if !use_inline {
            self.obj_offsets_overflow.reserve(item_count);
        }
        for (i, item) in draw_list.items().iter().enumerate() {
            let off = u64::from(self.alloc_uniform_slot(backend)) * self.object_stride;
            cmd.upload_buffer(self.object_buffer, off, bytemuck::bytes_of(&item.object));
            if use_inline {
                obj_offsets_inline[i] = off as u32;
            } else {
                self.obj_offsets_overflow.push(off as u32);
            }
        }
        let scene_ext_bg = md
            .ensure_scene_ext_bg(backend, self.scene_buffer, shadow_tex)
            .expect("scene ext bg");

        let msaa_guard = match self
            .msaa
            .begin_pass_attachment(backend, cmd, target, color_load)
        {
            Ok(g) => g,
            Err(error) => {
                log::error!("3D MSAA load preserve: {error}");
                self.multi_draw = Some(md);
                if let LoadOp::Clear(color) = color_load {
                    cmd.clear_color(target, color);
                }
                return;
            }
        };
        let depth = self.depth.as_ref().unwrap();
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-3d-draw-list-pass",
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
        pass.set_bind_group(
            0,
            scene_ext_bg,
            &[scene_offset as u32, lighting_offset as u32],
        );

        let (mut cur_pipe, mut cur_mat): (Option<PipelineId>, Option<MaterialId>) = (None, None);
        let i_stride = core::mem::size_of::<InstanceData3D>() as u64;
        for entry in draw_list.sorted_entries() {
            match entry.kind {
                DrawEntryKind::Single(idx) => {
                    let item = &draw_list.items()[idx as usize];
                    if !select_pipe_and_mat(
                        &mut pass,
                        &md,
                        item.material,
                        false,
                        &mut cur_pipe,
                        &mut cur_mat,
                    ) {
                        continue;
                    }
                    let obj_off = if use_inline {
                        obj_offsets_inline[idx as usize]
                    } else {
                        self.obj_offsets_overflow[idx as usize]
                    };
                    pass.set_bind_group(1, self.object_bind_group, &[obj_off]);
                    bind_mesh(&mut pass, item.mesh);
                    pass.draw_indexed(0..item.mesh.index_count, 0, 0..1);
                }
                DrawEntryKind::Instanced(idx) => {
                    let batch = &draw_list.instanced_batches()[idx as usize];
                    let Some(ibuf) = inst_buf else { continue };
                    if !select_pipe_and_mat(
                        &mut pass,
                        &md,
                        batch.material,
                        true,
                        &mut cur_pipe,
                        &mut cur_mat,
                    ) {
                        continue;
                    }
                    let off = inst_base_offset + u64::from(batch.instance_start) * i_stride;
                    let len = u64::from(batch.instance_count) * i_stride;
                    pass.set_bind_group(1, self.object_bind_group, &[0]);
                    bind_mesh(&mut pass, batch.mesh);
                    pass.set_vertex_buffer(1, ibuf, off, len);
                    pass.draw_indexed(0..batch.mesh.index_count, 0, 0..batch.instance_count);
                }
            }
        }
        drop(pass);
        self.msaa.finish_load_composite(backend, cmd, msaa_guard);
        self.multi_draw = Some(md);
    }
}
