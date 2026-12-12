//! Bottom banner occupancy includes the system navigation inset already.
use mp_platform::{BannerEventKind, BannerReply, SafeAreaInsets};

#[derive(Default)]
pub(crate) struct HostInsets {
    safe_insets: SafeAreaInsets,
    banner_height_px: u32,
}

impl HostInsets {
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
