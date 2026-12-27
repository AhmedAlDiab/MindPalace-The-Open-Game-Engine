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
        if delta_seconds.is_finite() && delta_seconds > 0.0 {
            self.hue = (self.hue + delta_seconds * 0.12).rem_euclid(1.0);
        }
    }

    fn render(&mut self, renderer: &mut RenderManager) {
        renderer.set_clear_color(Color::hsv(self.hue, 0.55, 0.85));

        self.frames = self.frames.wrapping_add(1);
        if self.frames.is_multiple_of(600) {
            log::info!(
                "m0 frame {} hue={:.3} size={:?}",
                self.frames,
                self.hue,
                renderer.size()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_and_negative_deltas_keep_hue_and_color_valid() {
        let mut game = M0Game::new();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0] {
            game.update(bad);
            assert!(game.hue.is_finite() && (0.0..1.0).contains(&game.hue));
            let color = Color::hsv(game.hue, 0.55, 0.85);
            for ch in [color.r, color.g, color.b, color.a] {
                assert!(ch.is_finite() && (0.0..=1.0).contains(&ch));
            }
        }
    }
}
