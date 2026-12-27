//! GPU resource state, dynamic lighting ring, and append-only instance buffer
//! for [`crate::Renderer3D`] multi-draw passes.

use mp_render::{
    AddressMode, BindGroupId, BindGroupLayoutId, BufferDesc, BufferId, BufferUsage, CompareFunc,
    FilterMode, GpuBackend, PipelineId, SamplerDesc, SamplerId, TextureDesc, TextureFormat,
    TextureId, TextureUsage,
};

use crate::material::{InstanceData3D, Material3D, MaterialDesc3D, MaterialId, PipelineKey};
use crate::multi_draw_helpers::{
    create_material_layout, create_scene_ext_bg, create_scene_ext_layout,
};
use crate::pipeline::DEPTH_FORMAT;
use crate::textured::Texture3D;

pub(crate) const LIGHTING_UNIFORM_BYTES: usize = 1264;
const INITIAL_INSTANCES: u32 = 128;

pub(crate) struct MultiDrawState {
    pub(crate) format: TextureFormat,
    pub(crate) scene_ext_layout: BindGroupLayoutId,
    pub(crate) material_layout: BindGroupLayoutId,
    pub(crate) pipelines: [Option<PipelineId>; PipelineKey::COUNT],
    pub(crate) shadow_single_pipe: Option<PipelineId>,
    pub(crate) shadow_instanced_pipe: Option<PipelineId>,
    pub(crate) lighting_buffer: BufferId,
    pub(crate) lighting_stride: u64,
    pub(crate) lighting_cap: u32,
    pub(crate) lighting_next: u32,
    pub(crate) scene_ext_bg: BindGroupId,
    pub(crate) scene_ext_bg_scene_buf: BufferId,
    pub(crate) scene_ext_bg_shadow_tex: TextureId,
    pub(crate) dummy_shadow_tex: TextureId,
    pub(crate) shadow_sampler: SamplerId,
    pub(crate) default_tex: Texture3D,
    pub(crate) materials: Vec<Option<Material3D>>,
    pub(crate) material_generations: Vec<u16>,
    pub(crate) default_material: MaterialId,
    pub(crate) instance_buffer: BufferId,
    pub(crate) instance_cap: u32,
    pub(crate) instance_next: u32,
    pub(crate) deferred_buffers: Vec<BufferId>,
    pub(crate) deferred_bind_groups: Vec<BindGroupId>,
}

fn align_up(size: usize, align: u64) -> u64 {
    let a = align.max(1);
    (size as u64).div_ceil(a) * a
}

impl MultiDrawState {
    pub(crate) fn new(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        scene_buf: BufferId,
    ) -> Result<Self, String> {
        let align = u64::from(backend.limits().min_uniform_buffer_offset_alignment.max(1));
        let lighting_stride = align_up(LIGHTING_UNIFORM_BYTES, align);
        let lighting_cap = 64_u32;
        let scene_ext_layout = create_scene_ext_layout(backend)?;
        let material_layout = create_material_layout(backend)?;
        let lighting_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-lighting",
                size: lighting_stride * u64::from(lighting_cap),
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        let dummy_shadow_tex = backend
            .create_texture(&TextureDesc {
                label: "mp-3d-shadow-dummy",
                width: 1,
                height: 1,
                format: DEPTH_FORMAT,
                usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
                sample_count: 1,
            })
            .map_err(|e| e.to_string())?;
        let shadow_sampler = backend
            .create_sampler(&SamplerDesc {
                label: "mp-3d-shadow-sampler",
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: Some(CompareFunc::LessEqual),
            })
            .map_err(|e| e.to_string())?;
        let scene_ext_bg = create_scene_ext_bg(
            backend,
            scene_ext_layout,
            scene_buf,
            lighting_buffer,
            dummy_shadow_tex,
            shadow_sampler,
        )?;
        let default_tex = Texture3D::white_1x1(backend);
        let instance_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-instances",
                size: u64::from(INITIAL_INSTANCES) * core::mem::size_of::<InstanceData3D>() as u64,
                usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        let mut state = Self {
            format,
            scene_ext_layout,
            material_layout,
            pipelines: [None; PipelineKey::COUNT],
            shadow_single_pipe: None,
            shadow_instanced_pipe: None,
            lighting_buffer,
            lighting_stride,
            lighting_cap,
            lighting_next: 0,
            scene_ext_bg,
            scene_ext_bg_scene_buf: scene_buf,
            scene_ext_bg_shadow_tex: dummy_shadow_tex,
            dummy_shadow_tex,
            shadow_sampler,
            default_tex,
            materials: Vec::new(),
            material_generations: Vec::new(),
            default_material: MaterialId(0),
            instance_buffer,
            instance_cap: INITIAL_INSTANCES,
            instance_next: 0,
            deferred_buffers: Vec::new(),
            deferred_bind_groups: Vec::new(),
        };
        state.default_material = state.create_material(backend, MaterialDesc3D::default())?;
        Ok(state)
    }

    pub(crate) fn rebuild_for_format(
        &mut self,
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) {
        if self.format == format {
            return;
        }
        for slot in &mut self.pipelines {
            if let Some(pipe) = slot.take() {
                backend.destroy_pipeline(pipe);
            }
        }
        self.format = format;
    }

    pub(crate) fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        for bg in self.deferred_bind_groups.drain(..) {
            backend.destroy_bind_group(bg);
        }
        for buf in self.deferred_buffers.drain(..) {
            backend.destroy_buffer(buf);
        }
    }

    pub(crate) fn ensure_scene_ext_bg(
        &mut self,
        backend: &mut dyn GpuBackend,
        scene_buf: BufferId,
        shadow_tex: TextureId,
    ) -> Result<BindGroupId, String> {
        if self.scene_ext_bg_scene_buf != scene_buf || self.scene_ext_bg_shadow_tex != shadow_tex {
            let bg = create_scene_ext_bg(
                backend,
                self.scene_ext_layout,
                scene_buf,
                self.lighting_buffer,
                shadow_tex,
                self.shadow_sampler,
            )?;
            let old = core::mem::replace(&mut self.scene_ext_bg, bg);
            self.deferred_bind_groups.push(old);
            self.scene_ext_bg_scene_buf = scene_buf;
            self.scene_ext_bg_shadow_tex = shadow_tex;
        }
        Ok(self.scene_ext_bg)
    }

    pub(crate) fn alloc_lighting_slot(
        &mut self,
        backend: &mut dyn GpuBackend,
        scene_buf: BufferId,
        shadow_tex: TextureId,
    ) -> u32 {
        if self.lighting_next >= self.lighting_cap {
            let cap = self.lighting_cap.saturating_mul(2).max(64);
            let buf = backend
                .create_buffer(&BufferDesc {
                    label: "mp-3d-lighting",
                    size: self.lighting_stride * u64::from(cap),
                    usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                })
                .expect("3D lighting uniform ring growth");
            let bg = create_scene_ext_bg(
                backend,
                self.scene_ext_layout,
                scene_buf,
                buf,
                shadow_tex,
                self.shadow_sampler,
            )
            .expect("3D scene ext bind group rebuild");
            self.deferred_buffers
                .push(core::mem::replace(&mut self.lighting_buffer, buf));
            self.deferred_bind_groups
                .push(core::mem::replace(&mut self.scene_ext_bg, bg));
            self.scene_ext_bg_scene_buf = scene_buf;
            self.scene_ext_bg_shadow_tex = shadow_tex;
            self.lighting_cap = cap;
        }
        let slot = self.lighting_next;
        self.lighting_next += 1;
        slot
    }

    pub(crate) fn alloc_instances(
        &mut self,
        backend: &mut dyn GpuBackend,
        count: u32,
    ) -> (BufferId, u64) {
        let needed = self.instance_next.saturating_add(count);
        if needed > self.instance_cap {
            let cap = needed.next_power_of_two().max(INITIAL_INSTANCES);
            let buf = backend
                .create_buffer(&BufferDesc {
                    label: "mp-3d-instances",
                    size: u64::from(cap) * core::mem::size_of::<InstanceData3D>() as u64,
                    usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
                })
                .expect("3D instance buffer growth");
            self.deferred_buffers
                .push(core::mem::replace(&mut self.instance_buffer, buf));
            self.instance_cap = cap;
            self.instance_next = 0;
        }
        let off = u64::from(self.instance_next) * core::mem::size_of::<InstanceData3D>() as u64;
        self.instance_next += count;
        (self.instance_buffer, off)
    }

    pub(crate) fn destroy(mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        for mat in self.materials.into_iter().flatten() {
            backend.destroy_bind_group(mat.bind_group);
            backend.destroy_buffer(mat.uniform_buffer);
        }
        for pipe in self.pipelines.into_iter().flatten() {
            backend.destroy_pipeline(pipe);
        }
        if let Some(p) = self.shadow_single_pipe {
            backend.destroy_pipeline(p);
        }
        if let Some(p) = self.shadow_instanced_pipe {
            backend.destroy_pipeline(p);
        }
        backend.destroy_buffer(self.instance_buffer);
        backend.destroy_bind_group(self.scene_ext_bg);
        backend.destroy_buffer(self.lighting_buffer);
        backend.destroy_sampler(self.shadow_sampler);
        backend.destroy_texture(self.dummy_shadow_tex);
        backend.destroy_bind_group_layout(self.material_layout);
        backend.destroy_bind_group_layout(self.scene_ext_layout);
        self.default_tex.destroy(backend);
    }
}
