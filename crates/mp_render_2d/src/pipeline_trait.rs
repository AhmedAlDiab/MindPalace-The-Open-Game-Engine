use mp_render::{GpuContext, RenderPipeline};

use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, ViewportRect};
use crate::renderer::Renderer2D;

/// Borrowing adapter so a [`Renderer2D`] runs inside
/// [`mp_render::RenderManager::render_frame_with_pipelines`]. The 2D pass
/// loads the existing colour attachment, including when drawn after a 3D pass.
pub struct RenderPipeline2D<'a> {
    renderer: &'a mut Renderer2D,
    batch: &'a mut QuadBatch,
    camera: CameraView,
    viewport: Option<ViewportRect>,
}

impl<'a> RenderPipeline2D<'a> {
    pub fn new(
        renderer: &'a mut Renderer2D,
        batch: &'a mut QuadBatch,
        camera: CameraView,
        viewport: Option<ViewportRect>,
    ) -> Self {
        Self {
            renderer,
            batch,
            camera,
            viewport,
        }
    }
}

impl RenderPipeline for RenderPipeline2D<'_> {
    fn name(&self) -> &'static str {
        "mp-render-2d"
    }

    fn draw(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        self.renderer.render(
            &gpu.device,
            &gpu.queue,
            encoder,
            target,
            (width, height),
            self.camera,
            self.viewport,
            self.batch,
        );
    }
}
