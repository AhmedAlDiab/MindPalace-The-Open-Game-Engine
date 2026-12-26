//! Resize-aware 4× MSAA color render target for resolved 3D passes.

use mp_core::Color;
use mp_render::{
    ColorAttachmentDesc, GpuBackend, LoadOp, RenderTargetDesc, RenderTargetId, RenderTargetRef,
    StoreOp, TextureFormat,
};

/// Owns an offscreen multisampled color buffer when `sample_count == 4`.
#[derive(Default)]
pub(crate) struct MsaaTarget3D {
    target: Option<RenderTargetId>,
    size: (u32, u32),
    format: Option<TextureFormat>,
    sample_count: u32,
}

impl MsaaTarget3D {
    pub fn new(sample_count: u32) -> Self {
        Self {
            target: None,
            size: (0, 0),
            format: None,
            sample_count: sample_count.max(1),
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

    /// Build a [`ColorAttachmentDesc`] that renders into the MSAA buffer and
    /// resolves directly into `resolve_dest` when `sample_count > 1`.
    pub fn color_attachment(
        &self,
        resolve_dest: RenderTargetRef,
        load: LoadOp<Color>,
    ) -> ColorAttachmentDesc {
        if let Some(msaa_id) = self.target {
            ColorAttachmentDesc {
                target: RenderTargetRef::Offscreen(msaa_id),
                resolve_target: Some(resolve_dest),
                load,
                store: if matches!(load, LoadOp::Clear(_)) {
                    StoreOp::Discard
                } else {
                    StoreOp::Store
                },
            }
        } else {
            ColorAttachmentDesc {
                target: resolve_dest,
                resolve_target: None,
                load,
                store: StoreOp::Store,
            }
        }
    }

    pub fn destroy(&mut self, backend: &mut dyn GpuBackend) {
        if let Some(old) = self.target.take() {
            backend.destroy_render_target(old);
        }
        self.size = (0, 0);
        self.format = None;
    }
}
