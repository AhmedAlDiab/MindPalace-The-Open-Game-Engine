//! Layered headless passes: additional draws into the same target without
//! clearing, optionally scissored (styled-UI Base/Scroll/Overlay passes).

use mp_core::Color;
use mp_render::{GpuBackend, RenderTargetRef};

use crate::headless::HeadlessRenderer;
use crate::pipeline::{CameraView, ViewportRect};
use crate::quad::QuadInstance;
use crate::scissor::ScissorRect;

impl HeadlessRenderer {
    /// Record one pass into the existing frame. `clear = Some(..)` starts a
    /// fresh frame (the only clearing pass); `None` composites over what is
    /// already there. `scissor` clips this pass only.
    pub fn render_pass(
        &mut self,
        clear: Option<Color>,
        instances: &[QuadInstance],
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        scissor: Option<ScissorRect>,
    ) {
        self.batch.clear();
        self.batch.extend(instances.iter().copied());
        self.renderer.begin_frame();
        self.cmd.reset();

        let target_ref = RenderTargetRef::Offscreen(self.target.id);
        if let Some(clear) = clear {
            self.cmd
                .clear_target("mp-headless-clear", target_ref, clear);
        }
        self.renderer.record_scissored(
            &mut self.backend,
            &mut self.cmd,
            target_ref,
            canvas,
            camera,
            viewport,
            &mut self.batch,
            scissor,
        );
        if let Err(error) = self.backend.submit(&self.cmd) {
            log::error!("headless submit failed: {error}");
        }
    }
}
