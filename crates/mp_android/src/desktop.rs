//! Host stub so the workspace checks on desktop.
//!
//! The real desktop preview will use `winit`. Until then this keeps `Game`
//! type-checked on non-Android targets without pulling in Android-only crates.

use mp_platform::{PlatformServices, UiCommand, UiDispatcher};

use crate::Game;

/// Placeholder application handle.
#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopApp;

/// Desktop implementation of the platform seam.
#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopPlatform;

impl UiDispatcher for DesktopPlatform {
    fn dispatch(&self, command: UiCommand) {
        log::info!("[desktop] {command}");
    }
}

impl PlatformServices for DesktopPlatform {
    fn name(&self) -> &'static str {
        "desktop"
    }

    fn can_present(&self) -> bool {
        false
    }

    fn set_keep_screen_on(&self, _keep_on: bool) {}
}

/// No-op loop used only by `cargo check`/tests on the host.
pub fn run<G: Game + 'static>(_app: DesktopApp, _game: G) {
    log::warn!("desktop preview is not wired up yet; mp_android::run is a no-op here");
}
