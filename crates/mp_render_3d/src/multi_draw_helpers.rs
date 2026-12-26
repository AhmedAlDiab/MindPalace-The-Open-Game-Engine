//! Shared bind-group layout and draw-binding helpers for multi-draw 3D passes.

use mp_render::{
    BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId, BindingType,
    BufferId, GpuBackend, IndexFormat, PassRecorder, PipelineId, SamplerId, ShaderStage, TextureId,
};

use crate::material::{MaterialId, PipelineKey};
use crate::mesh::MeshSlice3D;
use crate::multi_draw_state::{LIGHTING_UNIFORM_BYTES, MultiDrawState};
use crate::uniforms::SceneUniform;

pub(crate) fn make_bgl_entry(
    binding: u32,
    visibility: ShaderStage,
    ty: BindingType,
) -> BindGroupLayoutEntryDesc {
    BindGroupLayoutEntryDesc {
        binding,
        visibility,
        ty,
    }
}

pub(crate) fn create_scene_ext_layout(
    backend: &mut dyn GpuBackend,
) -> Result<BindGroupLayoutId, String> {
    let entries = [
        make_bgl_entry(
            0,
            ShaderStage::VERTEX_FRAGMENT,
            BindingType::UniformBuffer {
                has_dynamic_offset: true,
                min_binding_size: core::mem::size_of::<SceneUniform>() as u64,
            },
        ),
        make_bgl_entry(
            1,
            ShaderStage::FRAGMENT,
            BindingType::UniformBuffer {
                has_dynamic_offset: true,
                min_binding_size: LIGHTING_UNIFORM_BYTES as u64,
            },
        ),
        make_bgl_entry(2, ShaderStage::FRAGMENT, BindingType::TextureDepth2D),
        make_bgl_entry(3, ShaderStage::FRAGMENT, BindingType::SamplerComparison),
    ];
    backend
        .create_bind_group_layout("mp-3d-scene-ext-layout", &entries)
        .map_err(|e| e.to_string())
}

pub(crate) fn create_material_layout(
    backend: &mut dyn GpuBackend,
) -> Result<BindGroupLayoutId, String> {
    let entries = [
        make_bgl_entry(
            0,
            ShaderStage::FRAGMENT,
            BindingType::UniformBuffer {
                has_dynamic_offset: false,
                min_binding_size: core::mem::size_of::<crate::MaterialUniform>() as u64,
            },
        ),
        make_bgl_entry(
            1,
            ShaderStage::FRAGMENT,
            BindingType::Texture2D { filterable: true },
        ),
        make_bgl_entry(2, ShaderStage::FRAGMENT, BindingType::SamplerFiltering),
    ];
    backend
        .create_bind_group_layout("mp-3d-material-layout", &entries)
        .map_err(|e| e.to_string())
}

pub(crate) fn create_scene_ext_bg(
    backend: &mut dyn GpuBackend,
    layout: BindGroupLayoutId,
    scene_buf: BufferId,
    lighting_buf: BufferId,
    shadow_tex: TextureId,
    shadow_sampler: SamplerId,
) -> Result<BindGroupId, String> {
    let entries = [
        BindGroupEntryDesc::Buffer {
            binding: 0,
            buffer: scene_buf,
            offset: 0,
            size: core::mem::size_of::<SceneUniform>() as u64,
        },
        BindGroupEntryDesc::Buffer {
            binding: 1,
            buffer: lighting_buf,
            offset: 0,
            size: LIGHTING_UNIFORM_BYTES as u64,
        },
        BindGroupEntryDesc::Texture {
            binding: 2,
            texture: shadow_tex,
        },
        BindGroupEntryDesc::Sampler {
            binding: 3,
            sampler: shadow_sampler,
        },
    ];
    backend
        .create_bind_group("mp-3d-scene-ext-bg", layout, &entries)
        .map_err(|e| e.to_string())
}

pub(crate) fn bind_mesh(pass: &mut PassRecorder<'_>, mesh: MeshSlice3D) {
    let v_stride = core::mem::size_of::<crate::Vertex3D>() as u64;
    pass.set_vertex_buffer(
        0,
        mesh.vertex_buffer,
        0,
        u64::from(mesh.vertex_count) * v_stride,
    );
    pass.set_index_buffer(
        mesh.index_buffer,
        0,
        u64::from(mesh.index_count) * 4,
        IndexFormat::Uint32,
    );
}

pub(crate) fn select_pipe_and_mat(
    pass: &mut PassRecorder<'_>,
    md: &MultiDrawState,
    mat_id: MaterialId,
    instanced: bool,
    cur_pipe: &mut Option<PipelineId>,
    cur_mat: &mut Option<MaterialId>,
) -> bool {
    let Some(mat) = md.materials.get(mat_id.0 as usize).and_then(|s| s.as_ref()) else {
        return false;
    };
    let key = PipelineKey {
        pass: mat.desc.pass,
        instanced,
        double_sided: mat.desc.double_sided,
    };
    if let Some(p) = md.pipelines[key.index()]
        && *cur_pipe != Some(p)
    {
        pass.set_pipeline(p);
        *cur_pipe = Some(p);
    }
    if *cur_mat != Some(mat_id) {
        pass.set_bind_group(2, mat.bind_group, &[]);
        *cur_mat = Some(mat_id);
    }
    true
}
