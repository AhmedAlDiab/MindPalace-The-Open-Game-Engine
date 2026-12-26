use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use crate::pipeline::DEPTH_FORMAT;
use crate::renderer::{DepthTarget, Renderer3D};

#[cfg(not(target_arch = "wasm32"))]
type DepthFuture = Pin<Box<dyn Future<Output = Option<wgpu::Error>> + Send>>;
#[cfg(target_arch = "wasm32")]
type DepthFuture = Pin<Box<dyn Future<Output = Option<wgpu::Error>>>>;

pub(super) struct PendingDepthCheck {
    pub(super) size: (u32, u32),
    pub(super) future: DepthFuture,
    pub(super) candidate: Option<DepthTarget>,
}

impl Renderer3D {
    /// Recreate depth only on resize. Validation completes on subsequent frames.
    pub fn ensure_depth(
        &mut self,
        device: &wgpu::Device,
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
            .as_ref()
            .is_some_and(|check| check.size == size)
        {
            return Ok(());
        }
        if self.depth.as_ref().is_some_and(|depth| depth.size == size) {
            return Ok(());
        }
        let limit = device.limits().max_texture_dimension_2d;
        if size.0.max(size.1) > limit {
            self.failed_depth = Some(size);
            return Err(format!(
                "invalid depth texture {}x{} (device limit {limit})",
                size.0, size.1
            ));
        }
        // Keep the existing candidate paired with its check if resize validation
        // fails. Only a replacement target may supersede that pending result.
        self.pending_depth_check = None;
        self.create_depth(
            device,
            size,
            &wgpu::TextureDescriptor {
                label: Some("mp-3d-depth"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: self.sample_count(),
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        )
    }

    fn create_depth(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> Result<(), String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let texture = device.create_texture(descriptor);
        // Include view validation, then inspect the scope before using the view.
        // Native wgpu-core returns Ready synchronously. A Pending candidate stays
        // drawable for frame one; a later validation error latches the fallback.
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.accept_depth_check(PendingDepthCheck {
            size,
            future: Box::pin(scope.pop()),
            candidate: Some(DepthTarget { view, size }),
        })
    }

    pub(super) fn accept_depth_check(
        &mut self,
        mut check: PendingDepthCheck,
    ) -> Result<(), String> {
        match check
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(Some(error)) => {
                self.depth = None;
                self.failed_depth = Some(check.size);
                self.pending_depth_check = None;
                return Err(error.to_string());
            }
            Poll::Ready(None) => self.depth = check.candidate.take(),
            Poll::Pending => {
                self.depth = check.candidate.as_ref().map(|depth| DepthTarget {
                    view: depth.view.clone(),
                    size: depth.size,
                });
                self.pending_depth_check = Some(check);
                return Ok(());
            }
        }
        self.pending_depth_check = None;
        Ok(())
    }

    pub(super) fn poll_depth_check(&mut self, device: &wgpu::Device) {
        let Some(check) = self.pending_depth_check.as_mut() else {
            return;
        };
        let _ = device.poll(wgpu::PollType::Poll);
        let Poll::Ready(error) = check
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            return;
        };
        let Some(check) = self.pending_depth_check.take() else {
            return;
        };
        let size = check.size;
        if self.depth.as_ref().is_none_or(|depth| {
            depth.size != size
                || check
                    .candidate
                    .as_ref()
                    .is_some_and(|candidate| candidate.view != depth.view)
        }) {
            return;
        }
        if let Some(error) = error {
            log::error!("3D depth: {error}");
            self.depth = None;
            self.failed_depth = Some(size);
        } else if let Some(candidate) = check.candidate {
            self.depth = Some(candidate);
        }
    }
}

#[cfg(test)]
#[path = "depth_tests.rs"]
mod tests;
