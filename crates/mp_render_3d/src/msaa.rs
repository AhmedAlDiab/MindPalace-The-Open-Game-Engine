//! Resize-aware 4× MSAA color render target for resolved 3D passes.

use mp_core::Color;
use mp_render::{
    ColorAttachmentDesc, CommandList, GpuBackend, LoadOp, RenderTargetDesc, RenderTargetId,
    RenderTargetRef, StoreOp, TextureFormat, TextureId,
};

use crate::msaa_blit::MsaaBlitCache;

pub(crate) const MSAA_BLIT_WGSL: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    let x = f32((idx << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(idx & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
@fragment
fn fs_copy(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_samp, in.uv);
}
@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(src_tex, src_samp, in.uv);
    if (c.a <= 0.0) { return vec4<f32>(0.0, 0.0, 0.0, 0.0); }
    return vec4<f32>(c.rgb / c.a, c.a);
}
"#;

/// Active MSAA `LoadOp::Load` strategy for one recorded pass.
pub(crate) struct MsaaPassGuard {
    pub(crate) attachment: ColorAttachmentDesc,
    composite_scratch: Option<TextureId>,
    dest: RenderTargetRef,
    format: TextureFormat,
}

/// Owns an offscreen multisampled color buffer when `sample_count == 4`.
#[derive(Default)]
pub(crate) struct MsaaTarget3D {
    target: Option<RenderTargetId>,
    size: (u32, u32),
    format: Option<TextureFormat>,
    sample_count: u32,
    blit: MsaaBlitCache,
}

impl MsaaTarget3D {
    pub fn new(sample_count: u32) -> Self {
        Self {
            target: None,
            size: (0, 0),
            format: None,
            sample_count: sample_count.max(1),
            blit: MsaaBlitCache::default(),
        }
    }

    pub fn ensure(
        &mut self,
        backend: &mut dyn GpuBackend,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Result<Option<RenderTargetId>, String> {
        if self.sample_count <= 1 {
            return Ok(None);
        }
        let size = (width.max(1), height.max(1));
        if self.target.is_some() && self.size == size && self.format == Some(format) {
            return Ok(self.target);
        }
        if self.format.is_some() && self.format != Some(format) {
            self.blit.reset_format(backend);
        }
        if let Some(old) = self.target.take() {
            backend.destroy_render_target(old);
        }
        let info = backend
            .create_render_target(&RenderTargetDesc {
                label: "mp-3d-msaa-color",
                width: size.0,
                height: size.1,
                color_format: format,
                depth_format: None,
                sample_count: self.sample_count,
                readable_by_shader: false,
                copy_src: false,
            })
            .map_err(|e| e.to_string())?;
        self.target = Some(info.id);
        self.size = size;
        self.format = Some(format);
        Ok(Some(info.id))
    }

    /// Build a [`ColorAttachmentDesc`] that preserves prior target contents on
    /// `LoadOp::Load` when `sample_count > 1` (pre-copy for readable offscreen
    /// targets, transparent scratch + alpha composite otherwise).
    pub fn begin_pass_attachment(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        resolve_dest: RenderTargetRef,
        load: LoadOp<Color>,
    ) -> Result<MsaaPassGuard, String> {
        let format = self.format.unwrap_or(TextureFormat::Rgba8UnormSrgb);
        let Some(msaa_id) = self.target else {
            return Ok(MsaaPassGuard {
                attachment: ColorAttachmentDesc {
                    target: resolve_dest,
                    resolve_target: None,
                    load,
                    store: StoreOp::Store,
                },
                composite_scratch: None,
                dest: resolve_dest,
                format,
            });
        };
        if matches!(load, LoadOp::Clear(_)) {
            return Ok(MsaaPassGuard {
                attachment: ColorAttachmentDesc {
                    target: RenderTargetRef::Offscreen(msaa_id),
                    resolve_target: Some(resolve_dest),
                    load,
                    store: StoreOp::Discard,
                },
                composite_scratch: None,
                dest: resolve_dest,
                format,
            });
        }
        if let RenderTargetRef::Offscreen(rt_id) = resolve_dest
            && backend.render_target_is_readable(rt_id)
            && let Some(info) = backend.render_target_info(rt_id)
        {
            self.blit.record_copy_into_msaa(
                backend,
                cmd,
                info.color_texture,
                msaa_id,
                format,
                self.sample_count,
            )?;
            return Ok(MsaaPassGuard {
                attachment: ColorAttachmentDesc {
                    target: RenderTargetRef::Offscreen(msaa_id),
                    resolve_target: Some(resolve_dest),
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
                composite_scratch: None,
                dest: resolve_dest,
                format,
            });
        }
        let (scratch_id, scratch_tex) = self.blit.ensure_scratch(backend, self.size, format)?;
        Ok(MsaaPassGuard {
            attachment: ColorAttachmentDesc {
                target: RenderTargetRef::Offscreen(msaa_id),
                resolve_target: Some(RenderTargetRef::Offscreen(scratch_id)),
                load: LoadOp::Clear(Color::new(0.0, 0.0, 0.0, 0.0)),
                store: StoreOp::Discard,
            },
            composite_scratch: Some(scratch_tex),
            dest: resolve_dest,
            format,
        })
    }

    pub fn finish_load_composite(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        guard: MsaaPassGuard,
    ) {
        if let Some(scratch_tex) = guard.composite_scratch
            && let Err(err) =
                self.blit
                    .record_composite(backend, cmd, scratch_tex, guard.dest, guard.format)
        {
            log::error!("3D MSAA load composite: {err}");
        }
    }

    pub fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        self.blit.flush_deferred(backend);
    }

    pub fn reset_format(&mut self, backend: &mut dyn GpuBackend) {
        self.blit.reset_format(backend);
    }

    pub fn destroy(&mut self, backend: &mut dyn GpuBackend) {
        self.blit.destroy(backend);
        if let Some(old) = self.target.take() {
            backend.destroy_render_target(old);
        }
        self.size = (0, 0);
        self.format = None;
    }
}
