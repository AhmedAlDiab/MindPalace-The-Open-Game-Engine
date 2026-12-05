//! A minimal [`Game`] whose only job is to prove the surface loop.

use mp_android::Game;
use mp_core::Color;
use mp_platform::LifecycleEvent;
use mp_render::RenderManager;

/// Cycles hue slowly so a frozen frame is obvious at a glance.
pub struct M0Game {
    hue: f32,
    frames: u64,
}

impl M0Game {
    pub fn new() -> Self {
        Self {
            hue: 0.0,
            frames: 0,
        }
    }
}

impl Default for M0Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for M0Game {
    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        log::info!("m0 lifecycle: {event:?}");
    }

    fn update(&mut self, delta_seconds: f32) {
        self.hue = (self.hue + delta_seconds * 0.12).fract();
    }

    fn render(&mut self, renderer: &mut RenderManager) {
        // `Color::hsv` returns sRGB; the surface is sRGB, so convert to linear
        // before handing it to wgpu's clear value.
        let srgb = Color::hsv(self.hue, 0.55, 0.85);
        let [r, g, b, a] = srgb.to_linear();
        renderer.set_clear_color(Color::new(r, g, b, a));

        self.frames = self.frames.wrapping_add(1);
        if self.frames % 600 == 0 {
            log::info!(
                "m0 frame {} hue={:.3} size={:?}",
                self.frames,
                self.hue,
                renderer.size()
            );
        }
    }
}
