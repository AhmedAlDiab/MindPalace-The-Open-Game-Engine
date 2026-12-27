//! Fullscreen copy and composite helper passes for MSAA `LoadOp::Load` preservation.
//!
//! Uses only backend-agnostic `mp_render` handles and never touches `wgpu` directly.

use mp_core::Color;
use mp_render::{
    AddressMode, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BindingType, BlendModeDesc, ColorAttachmentDesc, ColorWriteMask, CommandList, CullMode,
    FilterMode, GpuBackend, LoadOp, PipelineDesc, PipelineId, RenderPassDesc, RenderTargetDesc,
    RenderTargetId, RenderTargetRef, SamplerDesc, SamplerId, ShaderStage, StoreOp, TextureFormat,
    TextureId,
};

use crate::msaa::MSAA_BLIT_WGSL;

/// Cached fullscreen blit/composite resources owned by [`crate::msaa::MsaaTarget3D`].
#[derive(Default)]
pub(crate) struct MsaaBlitCache {
    layout: Option<BindGroupLayoutId>,
    sampler: Option<SamplerId>,
    copy_msaa_pipe: Option<PipelineId>,
    composite_pipe: Option<PipelineId>,
    scratch_target: Option<RenderTargetId>,
    scratch_size: (u32, u32),
    scratch_format: Option<TextureFormat>,
    cached_bg: Option<(TextureId, BindGroupId)>,
    deferred_bgs: Vec<BindGroupId>,
    deferred_targets: Vec<RenderTargetId>,
}

impl MsaaBlitCache {
    fn ensure_common(
        &mut self,
        backend: &mut dyn GpuBackend,
    ) -> Result<(BindGroupLayoutId, SamplerId), String> {
        let layout = match self.layout {
            Some(l) => l,
            None => {
                let entries = [
                    BindGroupLayoutEntryDesc {
                        binding: 0,
                        visibility: ShaderStage::FRAGMENT,
                        ty: BindingType::Texture2D { filterable: true },
                    },
                    BindGroupLayoutEntryDesc {
                        binding: 1,
                        visibility: ShaderStage::FRAGMENT,
                        ty: BindingType::SamplerFiltering,
                    },
                ];
                let l = backend
                    .create_bind_group_layout("mp-3d-msaa-blit-layout", &entries)
                    .map_err(|e| e.to_string())?;
                self.layout = Some(l);
                l
            }
        };
        let sampler = match self.sampler {
            Some(s) => s,
            None => {
                let desc = SamplerDesc {
                    label: "mp-3d-msaa-blit-sampler",
                    address_u: AddressMode::ClampToEdge,
                    address_v: AddressMode::ClampToEdge,
                    mag_filter: FilterMode::Nearest,
                    min_filter: FilterMode::Nearest,
                    compare: None,
                };
                let s = backend.create_sampler(&desc).map_err(|e| e.to_string())?;
                self.sampler = Some(s);
                s
            }
        };
        Ok((layout, sampler))
    }

    fn bind_group_for(
        &mut self,
        backend: &mut dyn GpuBackend,
        texture: TextureId,
    ) -> Result<BindGroupId, String> {
        if let Some((cached_tex, bg)) = self.cached_bg
            && cached_tex == texture
        {
            return Ok(bg);
        }
        let (layout, sampler) = self.ensure_common(backend)?;
        let entries = [
            BindGroupEntryDesc::Texture {
                binding: 0,
                texture,
            },
            BindGroupEntryDesc::Sampler {
                binding: 1,
                sampler,
            },
        ];
        let bg = backend
            .create_bind_group("mp-3d-msaa-blit-bg", layout, &entries)
            .map_err(|e| e.to_string())?;
        if let Some((_, old_bg)) = self.cached_bg.replace((texture, bg)) {
            self.deferred_bgs.push(old_bg);
        }
        Ok(bg)
    }

    fn ensure_pipe(
        &mut self,
        backend: &mut dyn GpuBackend,
        composite: bool,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<PipelineId, String> {
        let slot = if composite {
            &self.composite_pipe
        } else {
            &self.copy_msaa_pipe
        };
        if let Some(p) = *slot {
            return Ok(p);
        }
        let (label, fragment_entry, blend, samples) = if composite {
            (
                "mp-3d-msaa-composite-pipe",
                "fs_composite",
                Some(BlendModeDesc::Alpha),
                1,
            )
        } else {
            ("mp-3d-msaa-copy-pipe", "fs_copy", None, sample_count)
        };
        let (layout, _) = self.ensure_common(backend)?;
        let p = backend
            .create_pipeline(&PipelineDesc {
                label,
                wgsl: MSAA_BLIT_WGSL,
                vertex_entry: "vs_main",
                fragment_entry: Some(fragment_entry),
                bind_group_layouts: &[layout],
                vertex_buffers: &[],
                color_format: Some(format),
                blend,
                color_write_mask: ColorWriteMask::ALL,
                cull_mode: CullMode::None,
                depth_stencil: None,
                sample_count: samples,
            })
            .map_err(|e| e.to_string())?;
        if composite {
            self.composite_pipe = Some(p);
        } else {
            self.copy_msaa_pipe = Some(p);
        }
        Ok(p)
    }

    pub(crate) fn ensure_scratch(
        &mut self,
        backend: &mut dyn GpuBackend,
        size: (u32, u32),
        format: TextureFormat,
    ) -> Result<(RenderTargetId, TextureId), String> {
        if let Some(id) = self.scratch_target
            && self.scratch_size == size
            && self.scratch_format == Some(format)
            && let Some(info) = backend.render_target_info(id)
        {
            return Ok((id, info.color_texture));
        }
        if let Some(old) = self.scratch_target.take() {
            self.deferred_targets.push(old);
        }
        let info = backend
            .create_render_target(&RenderTargetDesc {
                label: "mp-3d-msaa-scratch",
                width: size.0,
                height: size.1,
                color_format: format,
                depth_format: None,
                sample_count: 1,
                readable_by_shader: true,
                copy_src: false,
            })
            .map_err(|e| e.to_string())?;
        self.scratch_target = Some(info.id);
        self.scratch_size = size;
        self.scratch_format = Some(format);
        Ok((info.id, info.color_texture))
    }

    fn record_fullscreen_pass(
        cmd: &mut CommandList,
        label: &'static str,
        color: ColorAttachmentDesc,
        pipe: PipelineId,
        bg: BindGroupId,
    ) {
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label,
            color: Some(color),
            depth_stencil: None,
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(crate) fn record_copy_into_msaa(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        src_tex: TextureId,
        msaa_id: RenderTargetId,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<(), String> {
        let pipe = self.ensure_pipe(backend, false, format, sample_count)?;
        let bg = self.bind_group_for(backend, src_tex)?;
        let color = ColorAttachmentDesc::clear(
            RenderTargetRef::Offscreen(msaa_id),
            Color::new(0.0, 0.0, 0.0, 0.0),
        );
        Self::record_fullscreen_pass(cmd, "mp-3d-msaa-precopy", color, pipe, bg);
        Ok(())
    }

    pub(crate) fn record_composite(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        scratch_tex: TextureId,
        dest: RenderTargetRef,
        format: TextureFormat,
    ) -> Result<(), String> {
        let pipe = self.ensure_pipe(backend, true, format, 1)?;
        let bg = self.bind_group_for(backend, scratch_tex)?;
        let color = ColorAttachmentDesc {
            target: dest,
            resolve_target: None,
            load: LoadOp::Load,
            store: StoreOp::Store,
        };
        Self::record_fullscreen_pass(cmd, "mp-3d-msaa-composite", color, pipe, bg);
        Ok(())
    }

    pub(crate) fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        for bg in self.deferred_bgs.drain(..) {
            backend.destroy_bind_group(bg);
        }
        for rt in self.deferred_targets.drain(..) {
            backend.destroy_render_target(rt);
        }
    }

    pub(crate) fn reset_format(&mut self, backend: &mut dyn GpuBackend) {
        if let Some(p) = self.copy_msaa_pipe.take() {
            backend.destroy_pipeline(p);
        }
        if let Some(p) = self.composite_pipe.take() {
            backend.destroy_pipeline(p);
        }
        if let Some((_, bg)) = self.cached_bg.take() {
            backend.destroy_bind_group(bg);
        }
        if let Some(rt) = self.scratch_target.take() {
            backend.destroy_render_target(rt);
        }
        self.scratch_size = (0, 0);
        self.scratch_format = None;
    }

    pub(crate) fn destroy(&mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        self.reset_format(backend);
        if let Some(s) = self.sampler.take() {
            backend.destroy_sampler(s);
        }
        if let Some(l) = self.layout.take() {
            backend.destroy_bind_group_layout(l);
        }
    }
}
