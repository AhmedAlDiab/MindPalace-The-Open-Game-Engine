use mp_render::{FrameContext, RenderPipeline};

use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, ViewportRect};
use crate::renderer::Renderer2D;

/// Borrowing adapter so a [`Renderer2D`] runs inside
/// [`mp_render::RenderManager::render_frame_with_pipelines`].
pub struct RenderPipeline2D<'a> {
    renderer: &'a mut Renderer2D,
    batch: &'a mut QuadBatch,
    camera: CameraView,
    viewport: Option<ViewportRect>,
}

impl<'a> RenderPipeline2D<'a> {
    /// Create a new instance.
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

    fn draw(&mut self, frame: &mut FrameContext<'_>) {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        if self.renderer.format() != frame.format {
            log::error!(
                "Synchronous 2D format rebuild is unsupported in browsers; await \
                 Renderer2D::rebuild_for_format_async before drawing to {:?}",
                frame.format
            );
            return;
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        if self.renderer.format() != frame.format
            && let Err(error) = self
                .renderer
                .rebuild_for_format_sync(frame.backend, frame.format)
        {
            log::error!("2D format rebuild: {error}");
            return;
        }
        self.renderer.begin_frame();
        self.renderer.record(
            frame.backend,
            frame.cmd,
            frame.target,
            (frame.width, frame.height),
            self.camera,
            self.viewport,
            self.batch,
        );
    }
}
