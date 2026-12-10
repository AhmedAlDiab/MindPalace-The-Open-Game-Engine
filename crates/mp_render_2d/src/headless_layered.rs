//! Layered headless passes: additional draws into the same target without
//! clearing, optionally scissored (styled-UI Base/Scroll/Overlay passes).

use mp_core::Color;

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

        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-headless-encoder"),
            });

        if let Some(clear) = clear {
            let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mp-headless-clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(clear.r),
                            g: f64::from(clear.g),
                            b: f64::from(clear.b),
                            a: f64::from(clear.a),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        self.renderer.render_scissored(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            &self.view,
            canvas,
            camera,
            viewport,
            &mut self.batch,
            scissor,
        );

        self.gpu.queue.submit(Some(encoder.finish()));
        if let Err(error) = self.gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("headless poll failed: {error}");
        }
    }
}
