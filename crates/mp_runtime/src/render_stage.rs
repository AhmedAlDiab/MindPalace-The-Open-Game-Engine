//! Optional custom render stage hosted ahead of the 2D/UI passes.
//!
//! This trait lives in `mp_runtime` so games can plug in 3D or custom GPU
//! passes without `mp_runtime`, `mp_player_host`, or `mp_runner` depending on
//! `mp_render_3d`. Pure 2D games leave [`crate::GamePlugin::render_stage`] at
//! its default `None` implementation and pay zero code-size overhead.

use mp_render::FrameContext;

use crate::GameApp;

/// A custom GPU pass executed before the 2D sprite and UI passes.
pub trait RenderStage: Send {
    /// Human-readable stage identifier for diagnostics.
    fn name(&self) -> &'static str;

    /// Whether this stage clears the colour attachment itself.
    ///
    /// When `true` (the default), the host skips the initial clear pass and
    /// subsequent 2D/UI passes composite directly over this stage's output
    /// using `LoadOp::Load`.
    fn clears_color(&self) -> bool {
        true
    }

    /// Update CPU-side uniforms or dynamic geometry from the simulation state
    /// before the frame command encoder starts.
    fn prepare(&mut self, app: &GameApp, width: u32, height: u32);

    /// Record draw commands into the shared frame command encoder.
    fn draw(&mut self, frame: &mut FrameContext<'_>);
}
