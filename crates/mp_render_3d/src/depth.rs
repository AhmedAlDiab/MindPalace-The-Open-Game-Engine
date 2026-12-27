use mp_render::{GpuBackend, TextureDesc, TextureId, TextureUsage};

use crate::pipeline::DEPTH_FORMAT;
use crate::renderer::{DepthTarget, Renderer3D};

impl Renderer3D {
    /// Recreate depth only on resize. Validation completes on subsequent frames.
    pub fn ensure_depth(
        &mut self,
        backend: &mut dyn GpuBackend,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let size = (width.max(1), height.max(1));
        if self.failed_depth == Some(size) {
            return Err("depth target previously failed validation".into());
        }
        self.failed_depth = None;
        if self
            .pending_depth_check
            .is_some_and(|(_, pending_size)| pending_size == size)
        {
            return Ok(());
        }
        if self.depth.as_ref().is_some_and(|depth| depth.size == size) {
            return Ok(());
        }
        let limit = backend.limits().max_texture_dimension_2d;
        if size.0.max(size.1) > limit {
            self.failed_depth = Some(size);
            return Err(format!(
                "invalid depth texture {}x{} (device limit {limit})",
                size.0, size.1
            ));
        }
        // Keep the existing candidate paired with its check if resize validation
        // fails. Only a replacement target may supersede that pending result.
        let desc = TextureDesc {
            label: "mp-3d-depth",
            width: size.0,
            height: size.1,
            format: DEPTH_FORMAT,
            usage: TextureUsage::RENDER_ATTACHMENT,
            sample_count: self.sample_count(),
        };
        let id = match backend.create_texture_pending_validation(&desc) {
            Ok(id) => id,
            Err(error) => {
                if let Some(old) = self.depth.take() {
                    backend.destroy_texture(old.id);
                }
                self.pending_depth_check = None;
                self.failed_depth = Some(size);
                return Err(error.to_string());
            }
        };
        self.accept_depth_check(backend, id, size)
    }

    pub(super) fn accept_depth_check(
        &mut self,
        backend: &mut dyn GpuBackend,
        id: TextureId,
        size: (u32, u32),
    ) -> Result<(), String> {
        match backend.poll_pending_texture_validation(id) {
            Some(Err(error)) => {
                backend.destroy_texture(id);
                if let Some(old) = self.depth.take() {
                    self.retire_depth_texture(backend, old.id);
                }
                self.pending_depth_check = None;
                self.failed_depth = Some(size);
                Err(error)
            }
            Some(Ok(())) => {
                if let Some(old) = self.depth.replace(DepthTarget { id, size }) {
                    self.retire_depth_texture(backend, old.id);
                }
                self.pending_depth_check = None;
                Ok(())
            }
            None => {
                if let Some(old) = self.depth.replace(DepthTarget { id, size }) {
                    self.retire_depth_texture(backend, old.id);
                }
                self.pending_depth_check = Some((id, size));
                Ok(())
            }
        }
    }

    pub(super) fn poll_depth_check(&mut self, backend: &mut dyn GpuBackend) {
        let Some((id, size)) = self.pending_depth_check else {
            return;
        };
        let Some(result) = backend.poll_pending_texture_validation(id) else {
            return;
        };
        self.pending_depth_check = None;
        if self
            .depth
            .as_ref()
            .is_none_or(|depth| depth.id != id || depth.size != size)
        {
            return;
        }
        if let Err(error) = result {
            log::error!("3D depth: {error}");
            if let Some(old) = self.depth.take() {
                backend.destroy_texture(old.id);
            }
            self.failed_depth = Some(size);
        }
    }
}

#[cfg(test)]
#[path = "depth_tests.rs"]
mod tests;
