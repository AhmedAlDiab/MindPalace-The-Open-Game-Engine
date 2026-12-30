//! Shared bind-group layout and draw-binding helpers for multi-draw 3D passes.

use mp_render::{
    AddressMode, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BindingType, BufferDesc, BufferId, BufferUsage, CompareFunc, FilterMode, GpuBackend,
    IndexFormat, PassRecorder, PipelineId, SamplerDesc, SamplerId, ShaderStage, TextureDesc,
    TextureId, TextureUsage,
};

use crate::material::{InstanceData3D, MaterialId, PipelineKey};
use crate::mesh::MeshSlice3D;
use crate::multi_draw_state::{LIGHTING_UNIFORM_BYTES, MultiDrawState};
use crate::pipeline::DEPTH_FORMAT;
use crate::textured::Texture3D;
use crate::uniforms::SceneUniform;

pub(crate) struct MultiDrawInitResources {
    pub(crate) lighting_buffer: BufferId,
    pub(crate) dummy_shadow_tex: TextureId,
    pub(crate) shadow_sampler: SamplerId,
    pub(crate) scene_ext_bg: BindGroupId,
    pub(crate) default_tex: Texture3D,
    pub(crate) instance_buffer: BufferId,
}

pub(crate) fn create_multi_draw_resources(
    backend: &mut dyn GpuBackend,
    scene_ext_layout: BindGroupLayoutId,
    material_layout: BindGroupLayoutId,
    scene_buf: BufferId,
    lighting_stride: u64,
    lighting_cap: u32,
    initial_instances: u32,
) -> Result<MultiDrawInitResources, String> {
    let mut init = (None, None, None, None);
    let res = (|| {
        let lb = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-lighting",
                size: lighting_stride * u64::from(lighting_cap),
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        init.0 = Some(lb);
        let tex = backend
            .create_texture(&TextureDesc {
                label: "mp-3d-shadow-dummy",
                width: 1,
                height: 1,
                format: DEPTH_FORMAT,
                usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
                sample_count: 1,
            })
            .map_err(|e| e.to_string())?;
        init.1 = Some(tex);
        let samp = backend
            .create_sampler(&SamplerDesc {
                label: "mp-3d-shadow-sampler",
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: Some(CompareFunc::LessEqual),
            })
            .map_err(|e| e.to_string())?;
        init.2 = Some(samp);
        let bg = create_scene_ext_bg(backend, scene_ext_layout, scene_buf, lb, tex, samp)?;
        init.3 = Some(bg);
        let dtex = Texture3D::white_1x1(backend);
        let ib = match backend.create_buffer(&BufferDesc {
            label: "mp-3d-instances",
            size: u64::from(initial_instances) * core::mem::size_of::<InstanceData3D>() as u64,
            usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
        }) {
            Ok(b) => b,
            Err(e) => {
                dtex.destroy(backend);
                return Err(e.to_string());
            }
        };
        Ok(MultiDrawInitResources {
            lighting_buffer: lb,
            dummy_shadow_tex: tex,
            shadow_sampler: samp,
            scene_ext_bg: bg,
            default_tex: dtex,
            instance_buffer: ib,
        })
    })();
    if res.is_err() {
        if let Some(bg) = init.3 {
            backend.destroy_bind_group(bg);
        }
        if let Some(s) = init.2 {
            backend.destroy_sampler(s);
        }
        if let Some(t) = init.1 {
            backend.destroy_texture(t);
        }
        if let Some(b) = init.0 {
            backend.destroy_buffer(b);
        }
        backend.destroy_bind_group_layout(material_layout);
        backend.destroy_bind_group_layout(scene_ext_layout);
    }
    res
}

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
    let Some(mat) = md.get_material(mat_id) else {
        return false;
    };
    let key = PipelineKey {
        pass: mat.desc.pass,
        instanced,
        double_sided: mat.desc.double_sided,
    };
    let Some(p) = md.pipelines[key.index()] else {
        return false;
    };
    if *cur_pipe != Some(p) {
        pass.set_pipeline(p);
        *cur_pipe = Some(p);
    }
    if *cur_mat != Some(mat_id) {
        pass.set_bind_group(2, mat.bind_group, &[]);
        *cur_mat = Some(mat_id);
    }
    true
}
