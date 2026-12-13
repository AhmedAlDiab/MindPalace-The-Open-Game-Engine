//! Bottom banner occupancy includes the system navigation inset already.
use mp_platform::{BannerEventKind, BannerReply, SafeAreaInsets};

#[derive(Default)]
pub(crate) struct HostInsets {
    safe_insets: SafeAreaInsets,
    banner_height_px: u32,
    surface: Option<(u32, u32)>,
}

impl HostInsets {
    pub(crate) fn surface_size(&self) -> Option<[u32; 2]> {
        self.surface.map(|(w, h)| [w, h])
    }

    pub(crate) fn set_surface(&mut self, surface: Option<(u32, u32)>) {
        if let Some((width, height)) = surface
            && width > 0
            && height > 0
        {
            self.surface = surface;
        }
    }

    /// Merge physical occupancy first, then reserve only its overlap with the
    /// fitted canvas. Round outward so fractional authored pixels remain safe.
    pub(crate) fn canvas_area(&self, canvas: (u32, u32)) -> SafeAreaInsets {
        let Some((width, height)) = self.surface else {
            return SafeAreaInsets::default();
        };
        if width == 0 || height == 0 || canvas.0 == 0 || canvas.1 == 0 {
            return SafeAreaInsets::default();
        }
        let surface = [width, height];
        let authored = [canvas.0 as f32, canvas.1 as f32];
        let scale = crate::canvas_to_physical_scale(surface, authored);
        let [margin_x, margin_y] = mp_runtime::viewport::canvas_physical_offset(surface, authored);
        let inset = self.effective();
        let convert = |pixels: u32, margin: f32, limit: u32| {
            ((pixels as f32 - margin).max(0.) / scale)
                .ceil()
                .min(limit as f32) as u32
        };
        SafeAreaInsets::new(
            convert(inset.left, margin_x, canvas.0),
            convert(inset.top, margin_y, canvas.1),
            convert(inset.right, margin_x, canvas.0),
            convert(inset.bottom, margin_y, canvas.1),
        )
    }

    pub(crate) fn set_safe_area(&mut self, insets: SafeAreaInsets) -> SafeAreaInsets {
        self.safe_insets = insets;
        self.effective()
    }

    pub(crate) fn apply_banner(&mut self, reply: &BannerReply) -> SafeAreaInsets {
        match reply.event {
            BannerEventKind::Shown => self.banner_height_px = reply.height_px,
            BannerEventKind::Hidden
            | BannerEventKind::Destroyed
            | BannerEventKind::LoadError
            | BannerEventKind::ShowError => self.banner_height_px = 0,
            _ => {}
        }
        self.effective()
    }

    fn effective(&self) -> SafeAreaInsets {
        SafeAreaInsets {
            bottom: self.safe_insets.bottom.max(self.banner_height_px),
            ..self.safe_insets
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_insets_scale_to_authored_canvas_after_banner_merge() {
        for (canvas, surface, safe, banner, expected) in [
            (
                (360, 640),
                (1080, 1920),
                SafeAreaInsets::new(9, 72, 15, 48),
                198,
                SafeAreaInsets::new(3, 24, 5, 66),
            ),
            (
                (1080, 2400),
                (1440, 3200),
                SafeAreaInsets::new(8, 32, 16, 48),
                200,
                SafeAreaInsets::new(6, 24, 12, 150),
            ),
        ] {
            let mut state = HostInsets::default();
            state.set_surface(Some(surface));
            state.set_safe_area(safe);
            state.apply_banner(&BannerReply {
                event: BannerEventKind::Shown,
                height_px: banner,
                ..BannerReply::default()
            });
            assert_eq!(state.canvas_area(canvas), expected);
            assert_eq!(
                state.canvas_area(canvas),
                expected,
                "conversion is not cumulative"
            );
        }
    }

    #[test]
    fn letterbox_and_pillarbox_margins_absorb_physical_occupancy() {
        let mut state = HostInsets::default();
        state.set_safe_area(SafeAreaInsets::new(120, 300, 120, 300));
        state.set_surface(Some((1080, 2400)));
        assert_eq!(
            state.canvas_area((360, 640)),
            SafeAreaInsets::new(40, 20, 40, 20)
        );
        state.set_surface(Some((1440, 1920)));
        assert_eq!(
            state.canvas_area((360, 640)),
            SafeAreaInsets::new(0, 100, 0, 100)
        );
        state.set_surface(None);
        assert_eq!(
            state.canvas_area((360, 640)),
            SafeAreaInsets::new(0, 100, 0, 100)
        );
    }

    #[test]
    fn surface_teardown_and_empty_rotation_sizes_retain_last_insets() {
        let mut state = HostInsets::default();
        state.set_safe_area(SafeAreaInsets::new(0, 72, 0, 48));
        assert_eq!(state.canvas_area((360, 640)), SafeAreaInsets::default());
        state.set_surface(Some((1080, 1920)));
        for unavailable in [None, Some((0, 1920)), Some((1080, 0))] {
            state.set_surface(unavailable);
            assert_eq!(
                state.canvas_area((360, 640)),
                SafeAreaInsets::new(0, 24, 0, 16)
            );
        }
        state.set_surface(Some((720, 1280)));
        assert_eq!(
            state.canvas_area((360, 640)),
            SafeAreaInsets::new(0, 36, 0, 24)
        );
    }

    #[test]
    fn banner_occupancy_merges_without_adding_navigation_twice() {
        let mut state = HostInsets::default();
        let safe = SafeAreaInsets::new(3, 24, 5, 48);
        assert_eq!(state.set_safe_area(safe), safe);
        let mut reply = BannerReply {
            event: BannerEventKind::Shown,
            height_px: 198, // 150 banner + 48 navigation.
            ..BannerReply::default()
        };
        assert_eq!(
            state.apply_banner(&reply),
            SafeAreaInsets::new(3, 24, 5, 198)
        );
        // System updates while visible must retain banner clearance.
        assert_eq!(state.set_safe_area(safe).bottom, 198);
        assert_eq!(
            state
                .set_safe_area(SafeAreaInsets::new(3, 24, 5, 240))
                .bottom,
            240
        );
        reply.height_px = 174; // Live navigation/layout change.
        state.set_safe_area(SafeAreaInsets::new(3, 24, 5, 24));
        assert_eq!(state.apply_banner(&reply).bottom, 174);
        reply.event = BannerEventKind::Loaded;
        reply.height_px = 0;
        assert_eq!(state.apply_banner(&reply).bottom, 174);
        for event in [
            BannerEventKind::Hidden,
            BannerEventKind::Destroyed,
            BannerEventKind::LoadError,
            BannerEventKind::ShowError,
        ] {
            reply.event = BannerEventKind::Shown;
            reply.height_px = 174;
            state.apply_banner(&reply);
            reply.event = event;
            assert_eq!(
                state.apply_banner(&reply),
                SafeAreaInsets::new(3, 24, 5, 24)
            );
        }
    }
}
