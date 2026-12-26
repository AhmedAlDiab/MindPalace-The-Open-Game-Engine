//! The only trait a game has to implement.

use mp_audio::AudioHandle;
use mp_platform::{LifecycleEvent, PlatformEvent};
use mp_render::{FrameStatus, RenderManager};
use mp_runtime::TouchEvent;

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

    /// Optionally record and present a complete frame. The default calls
    /// [`Game::render`] and returns `None`, selecting the framework's clear-only
    /// present path. A 2D game returns the status from `render_frame_with`.
    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        self.render(renderer);
        None
    }

    /// Release device-owned resources before the host replaces a lost GPU.
    /// Recreate them on the new device the next time `present` is called.
    fn on_device_lost(&mut self) {}

    /// Logical canvas used to scale physical touch coordinates. `None` keeps
    /// platform-specific handling inside the game and preserves M0 behavior.
    fn canvas_size(&self) -> Option<(u32, u32)> {
        None
    }

    /// Unified viewport mode shared by touch mapping, safe-area insets, and
    /// rendering. Defaults to `ViewportMode::Letterbox`.
    fn viewport_mode(&self) -> mp_runtime::viewport::ViewportMode {
        mp_runtime::viewport::ViewportMode::Letterbox
    }

    /// Receive one touch sample in logical canvas coordinates when
    /// [`Game::canvas_size`] is available, otherwise in physical pixels.
    /// Delivery occurs on the game thread before the next update.
    fn push_touch_event(&mut self, _event: TouchEvent) {}

    /// JVM-delivered platform event, drained from the lock-free queue at tick
    /// start. Default: ignore.
    fn on_platform_event(&mut self, _event: PlatformEvent) {}

    /// Whether AAudio may resume after `Resume`/`FocusGained`.
    ///
    /// Games that track Android audio focus return `false` while focus is lost
    /// (permanent or transient), so the host never unmutes over media that owns
    /// the focus. Defaults to `true` for games without an audio backend.
    fn can_resume_audio(&self) -> bool {
        true
    }

    /// Optional game-thread audio owner. The event pump pauses/stops it on
    /// Pause/Stop and resumes/reopens it on Resume.
    fn audio_mut(&mut self) -> Option<&mut AudioHandle> {
        None
    }
}

/// Whether the frame loop may step simulation, render, and play audio.
///
/// The activity must be resumed, the window must own input focus (the
/// notification shade steals it via `LostFocus`), and a surface must exist.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn simulation_active(
    activity_paused: bool,
    window_focused: bool,
    has_surface: bool,
) -> bool {
    !activity_paused && window_focused && has_surface
}

#[cfg(test)]
mod tests {
    use super::simulation_active;

    #[test]
    fn simulation_requires_resumed_focused_surface() {
        assert!(simulation_active(false, true, true));
        assert!(!simulation_active(true, true, true));
        assert!(!simulation_active(false, false, true));
        assert!(!simulation_active(false, true, false));
        assert!(!simulation_active(true, false, false));
    }
}
