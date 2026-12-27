//! Lifecycle vocabulary shared by every backend.

/// Insets, in physical pixels, that must stay clear of system UI / cutouts.
///
/// Values come from `GameActivity`'s content rect on Android. They are stored
/// in physical pixels because the renderer and touch input both work in
/// physical pixels; any density conversion happens in the UI layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafeAreaInsets {
    /// Left.
    pub left: u32,
    /// Top.
    pub top: u32,
    /// Right.
    pub right: u32,
    /// Bottom.
    pub bottom: u32,
}

impl SafeAreaInsets {
    /// Zero constant.
    pub const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// Create a new instance.
    pub const fn new(left: u32, top: u32, right: u32, bottom: u32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Build insets from an Android content rectangle.
    ///
    /// `GameActivity` reports the surface view's rectangle in window
    /// coordinates (`left`/`top` are offsets, `right`/`bottom` are edges), so
    /// the right/bottom insets are derived from the window size rather than
    /// read directly. An empty rectangle (common during early startup or a
    /// transient surface teardown) reports zero insets instead of treating the
    /// whole window as system UI.
    pub fn from_content_rect(
        rect: crate::lifecycle::ContentRect,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        if rect.width() == 0 || rect.height() == 0 {
            return Self::ZERO;
        }
        let left = rect.left.max(0) as u32;
        let top = rect.top.max(0) as u32;
        let right_edge = rect.right.max(0) as u32;
        let bottom_edge = rect.bottom.max(0) as u32;
        Self {
            left: left.min(window_width),
            top: top.min(window_height),
            right: window_width.saturating_sub(right_edge),
            bottom: window_height.saturating_sub(bottom_edge),
        }
    }
}

/// A rectangle in physical pixels. Mirrors `android_activity::Rect` without
/// leaking that dependency into the rest of the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentRect {
    /// Left.
    pub left: i32,
    /// Top.
    pub top: i32,
    /// Right.
    pub right: i32,
    /// Bottom.
    pub bottom: i32,
}

impl ContentRect {
    /// Width.
    pub const fn width(self) -> u32 {
        let width = self.right as i64 - self.left as i64;
        if width > 0 { width as u32 } else { 0 }
    }

    /// Height.
    pub const fn height(self) -> u32 {
        let height = self.bottom as i64 - self.top as i64;
        if height > 0 { height as u32 } else { 0 }
    }
}

/// Events the engine must react to. They are ordered the way Android delivers
/// them; a backend may coalesce them but must never reorder `Pause`/`Resume`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleEvent {
    /// The activity was started (visible, but not yet resumed).
    Start,
    /// The activity is in the foreground and may render/update again.
    Resume,
    /// The activity is partially hidden; stop updating and release the surface.
    Pause,
    /// The activity is fully hidden.
    Stop,
    /// The activity is being destroyed; the native loop must exit.
    Destroy,
    /// The window gained input focus.
    FocusGained,
    /// The window lost input focus.
    FocusLost,
    /// The system is short on memory. Drop caches, not user data.
    LowMemory,
    /// Device configuration changed (rotation, locale, font scale...).
    ConfigChanged,
    /// Safe-area insets changed.
    InsetsChanged(SafeAreaInsets),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_rect_size_is_never_negative() {
        let rect = ContentRect {
            left: 10,
            top: 10,
            right: 5,
            bottom: 4,
        };
        assert_eq!(rect.width(), 0);
        assert_eq!(rect.height(), 0);
    }

    #[test]
    fn content_rect_width_and_height_never_overflow_extreme_coords() {
        let full = ContentRect {
            left: i32::MIN,
            top: i32::MIN,
            right: i32::MAX,
            bottom: i32::MAX,
        };
        assert_eq!(full.width(), u32::MAX);
        assert_eq!(full.height(), u32::MAX);
        let inverted = ContentRect {
            left: i32::MAX,
            top: i32::MAX,
            right: i32::MIN,
            bottom: i32::MIN,
        };
        assert_eq!(inverted.width(), 0);
        assert_eq!(inverted.height(), 0);
    }

    #[test]
    fn insets_are_derived_from_window_edges() {
        // Surface view at (0, 60) sized 1080x2280 inside a 1080x2400 window:
        // a 60 px top inset and a 60 px bottom inset.
        let insets = SafeAreaInsets::from_content_rect(
            ContentRect {
                left: 0,
                top: 60,
                right: 1080,
                bottom: 2340,
            },
            1080,
            2400,
        );
        assert_eq!(insets, SafeAreaInsets::new(0, 60, 0, 60));
    }

    #[test]
    fn insets_clamp_negative_and_out_of_range_components() {
        let insets = SafeAreaInsets::from_content_rect(
            ContentRect {
                left: -3,
                top: 7,
                right: 2000,
                bottom: 1800,
            },
            1080,
            2400,
        );
        assert_eq!(insets, SafeAreaInsets::new(0, 7, 0, 600));
    }

    #[test]
    fn empty_content_rect_reports_zero_insets() {
        assert_eq!(
            SafeAreaInsets::from_content_rect(ContentRect::default(), 1080, 2400),
            SafeAreaInsets::ZERO
        );
        assert_eq!(
            SafeAreaInsets::from_content_rect(
                ContentRect {
                    left: 100,
                    top: 100,
                    right: 100,
                    bottom: 2400,
                },
                1080,
                2400,
            ),
            SafeAreaInsets::ZERO
        );
    }
}
