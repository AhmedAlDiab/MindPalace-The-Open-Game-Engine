//! The only trait a game has to implement.

use mp_platform::LifecycleEvent;
use mp_render::RenderManager;

/// Game entry point.
///
/// All three methods run on the same native thread that owns the surface, so
/// they may use non-`Send` state. `render` is followed by a framework clear +
/// present unless the surface is missing or paused.
pub trait Game {
    /// Lifecycle notification. Default: ignore.
    fn on_lifecycle(&mut self, _event: LifecycleEvent) {}

    /// Fixed-ish update step in seconds. Called only while resumed.
    fn update(&mut self, _delta_seconds: f32) {}

    /// Prepare a frame. Use [`RenderManager::set_clear_color`] for the M0
    /// surface test, or issue draw calls once pipelines exist.
    fn render(&mut self, _renderer: &mut RenderManager);
}
