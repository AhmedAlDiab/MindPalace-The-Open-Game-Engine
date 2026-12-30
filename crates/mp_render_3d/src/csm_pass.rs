//! 2×2 `Depth32Float` shadow atlas and depth-only CSM pass recording.

use mp_core::Color;
use mp_render::{
    BufferId, CommandList, DepthStencilAttachmentDesc, GpuBackend, IndexFormat, LoadOp,
    RenderPassDesc, RenderTargetRef, Scissor, StoreOp, TextureDesc, TextureId, TextureUsage,
    Viewport,
};

use crate::camera::{Camera3D, IDENTITY};
use crate::csm::{CsmCascades, compute_cascade_splits, compute_cascades};
use crate::draw_list::DrawList3D;
use crate::lights::{DirectionalLight3D, LightRig3D, LightingUniform, MAX_CSM_CASCADES};
use crate::material::{InstanceData3D, MaterialId, PassKind3D};
use crate::multi_draw_state::{LIGHTING_UNIFORM_BYTES, MultiDrawState};
use crate::pipeline::DEPTH_FORMAT;
use crate::renderer::{DepthOps3D, Renderer3D};
use crate::uniforms::SceneUniform;

/// Maximum single (non-instanced) shadow casters recorded per CSM shadow pass.
pub const MAX_SINGLE_SHADOW_CASTERS: usize = 64;

/// Manages the 2×2 `Depth32Float` directional shadow atlas texture.
#[derive(Default)]
pub(crate) struct ShadowAtlas3D {
    texture: Option<TextureId>,
    cascade_res: u32,
}
impl ShadowAtlas3D {
    pub fn ensure(
        &mut self,
        backend: &mut dyn GpuBackend,
        cascade_res: u32,
    ) -> Result<TextureId, String> {
        let max_dim = backend.limits().max_texture_dimension_2d.max(128);
        let res = crate::csm::effective_cascade_resolution(max_dim, cascade_res);
        if let Some(id) = self.texture
            && self.cascade_res == res
        {
            return Ok(id);
        }
        if let Some(old) = self.texture.take() {
            backend.destroy_texture(old);
        }
        let dim = res * 2;
        let id = backend
            .create_texture(&TextureDesc {
                label: "mp-3d-shadow-atlas",
                width: dim,
                height: dim,
                format: DEPTH_FORMAT,
                usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
                sample_count: 1,
            })
            .map_err(|e| e.to_string())?;
        self.texture = Some(id);
        self.cascade_res = res;
        Ok(id)
    }
    pub fn atlas_dim(&self) -> u32 {
        self.cascade_res.saturating_mul(2)
    }
    pub fn destroy(&mut self, backend: &mut dyn GpuBackend) {
        if let Some(old) = self.texture.take() {
            backend.destroy_texture(old);
        }
        self.cascade_res = 0;
    }
}
fn mat_casts_shadow(md: &MultiDrawState, flag: bool, mat_id: MaterialId) -> bool {
    flag && md
        .get_material(mat_id)
        .is_none_or(|m| m.desc.cast_shadows && !matches!(m.desc.pass, PassKind3D::Transparent))
}
fn bind_shadow_mesh(pass: &mut mp_render::PassRecorder<'_>, mesh: crate::mesh::MeshSlice3D) {
    let vs = core::mem::size_of::<crate::Vertex3D>() as u64;
    pass.set_vertex_buffer(0, mesh.vertex_buffer, 0, u64::from(mesh.vertex_count) * vs);
    pass.set_index_buffer(
        mesh.index_buffer,
        0,
        u64::from(mesh.index_count) * 4,
        IndexFormat::Uint32,
    );
}

impl Renderer3D {
    /// Record the depth-only 2×2 CSM shadow atlas pass and then the lit main pass.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_list_lit(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        width: u32,
        height: u32,
        camera: &Camera3D,
        dir_light: &DirectionalLight3D,
        rig: &LightRig3D,
        draw_list: &mut DrawList3D,
        color_load: LoadOp<Color>,
        depth_ops: DepthOps3D,
    ) {
        self.last_truncated_shadow_casters = 0;
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let mut pre_uploaded_instances = None;
        let (lighting, shadow_tex) = if dir_light.csm.enabled && !draw_list.is_empty() {
            let cascades = compute_cascades(camera, aspect, dir_light.direction, &dir_light.csm);
            if let Ok(atlas_id) = self
                .shadow_atlas
                .ensure(backend, dir_light.csm.cascade_resolution)
            {
                pre_uploaded_instances = self
                    .record_shadow_pass(backend, cmd, atlas_id, &cascades, dir_light, draw_list);
                let dim = self.shadow_atlas.atlas_dim() as f32;
                (
                    LightingUniform::build(
                        rig,
                        cascades.view_proj,
                        cascades.splits,
                        &dir_light.csm,
                        dim,
                        true,
                    ),
                    Some(atlas_id),
                )
            } else {
                (
                    LightingUniform::build(
                        rig,
                        [IDENTITY; MAX_CSM_CASCADES],
                        cascades.splits,
                        &dir_light.csm,
                        2.0,
                        false,
                    ),
                    None,
                )
            }
        } else {
            let splits =
                compute_cascade_splits(camera.near, dir_light.csm.shadow_distance, &dir_light.csm);
            (
                LightingUniform::build(
                    rig,
                    [IDENTITY; MAX_CSM_CASCADES],
                    splits,
                    &dir_light.csm,
                    2.0,
                    false,
                ),
                None,
            )
        };
        self.draw_list_in_viewport(
            backend,
            cmd,
            target,
            width,
            height,
            None,
            camera,
            &dir_light.to_legacy(),
            bytemuck::bytes_of(&lighting),
            shadow_tex,
            pre_uploaded_instances,
            draw_list,
            color_load,
            depth_ops,
        );
    }

    fn record_shadow_pass(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        atlas_id: TextureId,
        cascades: &CsmCascades,
        dir_light: &DirectionalLight3D,
        draw_list: &DrawList3D,
    ) -> Option<(BufferId, u64)> {
        if self.ensure_multi_draw(backend).is_err() {
            return None;
        }
        let object_layout = self.pipeline.object_layout;
        let mut md = self.multi_draw.take().unwrap();
        if md.lighting_next == 0 && md.instance_next == 0 {
            md.flush_deferred(backend);
        }
        // Filter single shadow casters into a fixed stack buffer (zero heap allocs).
        let mut casters = [(0usize, 0u32); MAX_SINGLE_SHADOW_CASTERS];
        let mut caster_count = 0usize;
        let mut truncated = 0usize;
        for (i, item) in draw_list.items().iter().enumerate() {
            if !mat_casts_shadow(&md, item.cast_shadows, item.material) {
                continue;
            }
            if caster_count < MAX_SINGLE_SHADOW_CASTERS {
                casters[caster_count].0 = i;
                caster_count += 1;
            } else {
                truncated += 1;
            }
        }
        self.last_truncated_shadow_casters = truncated;
        if truncated > 0 {
            log::warn!(
                "CSM shadow pass truncated {truncated} single shadow caster(s) beyond MAX_SINGLE_SHADOW_CASTERS ({MAX_SINGLE_SHADOW_CASTERS})"
            );
        }
        self.reserve_uniform_slots(
            backend,
            (cascades.count as usize).saturating_add(caster_count),
        );

        let single_pipe = md
            .ensure_shadow_pipeline(backend, object_layout, false)
            .ok();
        let inst_pipe = md.ensure_shadow_pipeline(backend, object_layout, true).ok();
        let dummy_lighting = [0_u8; LIGHTING_UNIFORM_BYTES];
        let l_off =
            u64::from(md.alloc_lighting_slot(backend, self.scene_buffer, md.dummy_shadow_tex))
                * md.lighting_stride;
        cmd.upload_buffer(md.lighting_buffer, l_off, &dummy_lighting);

        let inst_slice = draw_list.instance_data();
        let shared_instances = if !inst_slice.is_empty() {
            let (buf, off) = md.alloc_instances(backend, inst_slice.len() as u32);
            cmd.upload_buffer(buf, off, bytemuck::cast_slice(inst_slice));
            Some((buf, off))
        } else {
            None
        };

        let mut scene_offsets = [0_u32; MAX_CSM_CASCADES];
        for (c, vp) in cascades
            .view_proj
            .iter()
            .enumerate()
            .take(cascades.count as usize)
        {
            let mut s = SceneUniform::new(&Camera3D::default(), 1.0, &dir_light.to_legacy());
            s.view_proj = *vp;
            let off = u64::from(self.alloc_uniform_slot(backend)) * self.scene_stride;
            cmd.upload_buffer(self.scene_buffer, off, bytemuck::bytes_of(&s));
            scene_offsets[c] = off as u32;
        }
        for caster in &mut casters[..caster_count] {
            let item = &draw_list.items()[caster.0];
            let off = u64::from(self.alloc_uniform_slot(backend)) * self.object_stride;
            cmd.upload_buffer(self.object_buffer, off, bytemuck::bytes_of(&item.object));
            caster.1 = off as u32;
        }

        let scene_ext_bg = md
            .ensure_scene_ext_bg(backend, self.scene_buffer, md.dummy_shadow_tex)
            .expect("shadow scene ext bg");
        let tile = (self.shadow_atlas.atlas_dim() / 2).max(1);
        let i_stride = core::mem::size_of::<InstanceData3D>() as u64;

        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-3d-csm-shadow-pass",
            color: None,
            depth_stencil: Some(DepthStencilAttachmentDesc {
                texture: atlas_id,
                depth_load: Some(LoadOp::Clear(1.0)),
                depth_store: Some(StoreOp::Store),
                stencil_load: None,
                stencil_store: None,
            }),
        });
        for (c, &scene_off) in scene_offsets
            .iter()
            .enumerate()
            .take(cascades.count as usize)
        {
            let (col, row) = ((c & 1) as u32, ((c >> 1) & 1) as u32);
            pass.set_viewport(Viewport {
                x: (col * tile) as f32,
                y: (row * tile) as f32,
                width: tile as f32,
                height: tile as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            });
            pass.set_scissor(Scissor {
                x: col * tile,
                y: row * tile,
                width: tile,
                height: tile,
            });
            pass.set_bind_group(0, scene_ext_bg, &[scene_off, l_off as u32]);
            if let Some(pipe) = single_pipe {
                pass.set_pipeline(pipe);
                for &(item_idx, obj_off) in &casters[..caster_count] {
                    let item = &draw_list.items()[item_idx];
                    pass.set_bind_group(1, self.object_bind_group, &[obj_off]);
                    bind_shadow_mesh(&mut pass, item.mesh);
                    pass.draw_indexed(0..item.mesh.index_count, 0, 0..1);
                }
            }
            if let (Some(pipe), Some((ibuf, inst_base_off))) = (inst_pipe, shared_instances) {
                pass.set_pipeline(pipe);
                for batch in draw_list.instanced_batches() {
                    if !mat_casts_shadow(&md, batch.cast_shadows, batch.material) {
                        continue;
                    }
                    let off = inst_base_off + u64::from(batch.instance_start) * i_stride;
                    let len = u64::from(batch.instance_count) * i_stride;
                    pass.set_bind_group(1, self.object_bind_group, &[0]);
                    bind_shadow_mesh(&mut pass, batch.mesh);
                    pass.set_vertex_buffer(1, ibuf, off, len);
                    pass.draw_indexed(0..batch.mesh.index_count, 0, 0..batch.instance_count);
                }
            }
        }
        drop(pass);
        self.multi_draw = Some(md);
        shared_instances
    }
}
