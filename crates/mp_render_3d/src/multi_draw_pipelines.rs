//! Material table mutations and lazy pipeline compilation for [`MultiDrawState`].

use mp_render::{
    BindGroupEntryDesc, BindGroupId, BindGroupLayoutId, BlendModeDesc, BufferDesc, BufferId,
    BufferUsage, ColorWriteMask, CompareFunc, CullMode, DepthBiasDesc, DepthStencilDesc,
    GpuBackend, PipelineDesc, PipelineId, SamplerId, StencilStateDesc, TextureId,
};

use crate::material::{
    Material3D, MaterialDesc3D, MaterialId, MaterialUniform, MeshLayout3D, PassKind3D, PipelineKey,
};
use crate::multi_draw_state::MultiDrawState;
use crate::pipeline::{DEPTH_COMPARE, DEPTH_FORMAT};
use crate::shader_modules::{
    LIT_INSTANCED_WGSL, LIT_SINGLE_WGSL, SHADOW_DEPTH_INSTANCED_WGSL, SHADOW_DEPTH_SINGLE_WGSL,
    assemble_builtin_shader,
};

fn create_material_bg(
    backend: &mut dyn GpuBackend,
    layout: BindGroupLayoutId,
    uniform_buffer: BufferId,
    texture: TextureId,
    sampler: SamplerId,
) -> Result<BindGroupId, String> {
    backend
        .create_bind_group(
            "mp-3d-material-bg",
            layout,
            &[
                BindGroupEntryDesc::Buffer {
                    binding: 0,
                    buffer: uniform_buffer,
                    offset: 0,
                    size: core::mem::size_of::<MaterialUniform>() as u64,
                },
                BindGroupEntryDesc::Texture {
                    binding: 1,
                    texture,
                },
                BindGroupEntryDesc::Sampler {
                    binding: 2,
                    sampler,
                },
            ],
        )
        .map_err(|e| e.to_string())
}

impl MultiDrawState {
    pub(crate) fn create_material(
        &mut self,
        backend: &mut dyn GpuBackend,
        desc: MaterialDesc3D,
    ) -> Result<MaterialId, String> {
        let uniform = MaterialUniform::from_desc(&desc);
        let uniform_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-material",
                size: core::mem::size_of::<MaterialUniform>() as u64,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        backend
            .write_buffer_immediate(uniform_buffer, 0, bytemuck::bytes_of(&uniform))
            .map_err(|e| e.to_string())?;
        let (tex, samp) = desc
            .base_color_texture
            .unwrap_or((self.default_tex.id, self.default_tex.sampler));
        let bind_group =
            match create_material_bg(backend, self.material_layout, uniform_buffer, tex, samp) {
                Ok(bg) => bg,
                Err(e) => {
                    backend.destroy_buffer(uniform_buffer);
                    return Err(e);
                }
            };
        let mat = Material3D {
            desc,
            uniform,
            uniform_buffer,
            bind_group,
        };
        if let Some((idx, slot)) = self
            .materials
            .iter_mut()
            .enumerate()
            .find(|(_, s)| s.is_none())
        {
            *slot = Some(mat);
            Ok(MaterialId(idx as u32))
        } else {
            let id = MaterialId(self.materials.len() as u32);
            self.materials.push(Some(mat));
            Ok(id)
        }
    }

    pub(crate) fn update_material(
        &mut self,
        backend: &mut dyn GpuBackend,
        id: MaterialId,
        desc: MaterialDesc3D,
    ) -> Result<(), String> {
        let Some(mat) = self
            .materials
            .get_mut(id.0 as usize)
            .and_then(|s| s.as_mut())
        else {
            return Err("invalid material handle".to_owned());
        };
        let uniform = MaterialUniform::from_desc(&desc);
        backend
            .write_buffer_immediate(mat.uniform_buffer, 0, bytemuck::bytes_of(&uniform))
            .map_err(|e| e.to_string())?;
        if mat.desc.base_color_texture != desc.base_color_texture {
            let (tex, samp) = desc
                .base_color_texture
                .unwrap_or((self.default_tex.id, self.default_tex.sampler));
            let bg =
                create_material_bg(backend, self.material_layout, mat.uniform_buffer, tex, samp)?;
            let old = core::mem::replace(&mut mat.bind_group, bg);
            self.deferred_bind_groups.push(old);
        }
        mat.desc = desc;
        mat.uniform = uniform;
        Ok(())
    }

    pub(crate) fn destroy_material(&mut self, backend: &mut dyn GpuBackend, id: MaterialId) {
        if let Some(mat) = self.materials.get_mut(id.0 as usize).and_then(Option::take) {
            backend.destroy_bind_group(mat.bind_group);
            backend.destroy_buffer(mat.uniform_buffer);
        }
    }

    pub(crate) fn ensure_lit_pipeline(
        &mut self,
        backend: &mut dyn GpuBackend,
        object_layout: BindGroupLayoutId,
        sample_count: u32,
        key: PipelineKey,
    ) -> Result<PipelineId, String> {
        if let Some(pipe) = self.pipelines[key.index()] {
            return Ok(pipe);
        }
        let (root_name, root_src, layout) = if key.instanced {
            (
                "core/lit_instanced.wgsl",
                LIT_INSTANCED_WGSL,
                MeshLayout3D::INSTANCED,
            )
        } else {
            (
                "core/lit_single.wgsl",
                LIT_SINGLE_WGSL,
                MeshLayout3D::STANDARD,
            )
        };
        let pp = assemble_builtin_shader(root_name, root_src).map_err(|e| e.to_string())?;
        let layouts = [self.scene_ext_layout, object_layout, self.material_layout];
        let blend = matches!(key.pass, PassKind3D::Transparent).then_some(BlendModeDesc::Alpha);
        let depth_write = !matches!(key.pass, PassKind3D::Transparent);
        let pipe = backend
            .create_pipeline(&PipelineDesc {
                label: "mp-3d-lit-pipeline",
                wgsl: &pp.source,
                vertex_entry: "vs_main",
                fragment_entry: Some("fs_main"),
                bind_group_layouts: &layouts,
                vertex_buffers: layout.buffers,
                color_format: Some(self.format),
                blend,
                color_write_mask: ColorWriteMask::ALL,
                cull_mode: if key.double_sided {
                    CullMode::None
                } else {
                    CullMode::Back
                },
                depth_stencil: Some(DepthStencilDesc {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: depth_write,
                    depth_compare: DEPTH_COMPARE,
                    stencil: StencilStateDesc::default(),
                    bias: DepthBiasDesc::NONE,
                }),
                sample_count,
            })
            .map_err(|e| pp.source_map.remap_diagnostic(&e.to_string()))?;
        self.pipelines[key.index()] = Some(pipe);
        Ok(pipe)
    }

    pub(crate) fn ensure_shadow_pipeline(
        &mut self,
        backend: &mut dyn GpuBackend,
        object_layout: BindGroupLayoutId,
        instanced: bool,
    ) -> Result<PipelineId, String> {
        let slot = if instanced {
            &mut self.shadow_instanced_pipe
        } else {
            &mut self.shadow_single_pipe
        };
        if let Some(pipe) = *slot {
            return Ok(pipe);
        }
        let (name, src, layout) = if instanced {
            (
                "core/shadow_instanced.wgsl",
                SHADOW_DEPTH_INSTANCED_WGSL,
                MeshLayout3D::INSTANCED,
            )
        } else {
            (
                "core/shadow_single.wgsl",
                SHADOW_DEPTH_SINGLE_WGSL,
                MeshLayout3D::STANDARD,
            )
        };
        let pp = assemble_builtin_shader(name, src).map_err(|e| e.to_string())?;
        let layouts = [self.scene_ext_layout, object_layout];
        let pipe = backend
            .create_pipeline(&PipelineDesc {
                label: "mp-3d-shadow-pipeline",
                wgsl: &pp.source,
                vertex_entry: "vs_main",
                fragment_entry: None,
                bind_group_layouts: &layouts,
                vertex_buffers: layout.buffers,
                color_format: None,
                blend: None,
                color_write_mask: ColorWriteMask::EMPTY,
                cull_mode: CullMode::Back,
                depth_stencil: Some(DepthStencilDesc {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: CompareFunc::LessEqual,
                    stencil: StencilStateDesc::default(),
                    bias: DepthBiasDesc {
                        constant: 2,
                        slope_scale: 2.0,
                        clamp: 0.0,
                    },
                }),
                sample_count: 1,
            })
            .map_err(|e| pp.source_map.remap_diagnostic(&e.to_string()))?;
        *slot = Some(pipe);
        Ok(pipe)
    }
}
