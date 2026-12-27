//! Screen-space anchoring helpers for world-anchored UI pins.

use crate::tree::UIRect;

/// Which point of a pinned rect sits on the projected target point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinAnchor {
    #[default]
    /// Center variant.
    Center,
    /// Top variant.
    Top,
    /// Bottom variant.
    Bottom,
    /// Left variant.
    Left,
    /// Right variant.
    Right,
    /// Top left variant.
    TopLeft,
    /// Top right variant.
    TopRight,
    /// Bottom left variant.
    BottomLeft,
    /// Bottom right variant.
    BottomRight,
}

impl PinAnchor {
    /// Fraction of the rect's width and height to subtract from the point.
    pub fn fraction(self) -> [f32; 2] {
        match self {
            Self::Center => [0.5, 0.5],
            Self::Top => [0.5, 0.0],
            Self::Bottom => [0.5, 1.0],
            Self::Left => [0.0, 0.5],
            Self::Right => [1.0, 0.5],
            Self::TopLeft => [0.0, 0.0],
            Self::TopRight => [1.0, 0.0],
            Self::BottomLeft => [0.0, 1.0],
            Self::BottomRight => [1.0, 1.0],
        }
    }
}

/// Place a `size` rect so its anchor point sits at `point`.
pub fn anchored_rect(point: [f32; 2], size: [f32; 2], anchor: PinAnchor) -> UIRect {
    let fraction = anchor.fraction();
    UIRect {
        x: point[0] - size[0] * fraction[0],
        y: point[1] - size[1] * fraction[1],
        width: size[0],
        height: size[1],
    }
}

/// Clamp a rect fully inside `bounds` (no-op when it already fits).
pub fn clamp_rect_inside(rect: UIRect, bounds: [f32; 2]) -> UIRect {
    let max_w = bounds[0].max(0.0);
    let max_h = bounds[1].max(0.0);
    let width = rect.width.clamp(0.0, max_w);
    let height = rect.height.clamp(0.0, max_h);
    let max_x = (max_w - width).max(0.0);
    let max_y = (max_h - height).max(0.0);
    UIRect {
        x: rect.x.clamp(0.0, max_x),
        y: rect.y.clamp(0.0, max_y),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::{PinAnchor, anchored_rect, clamp_rect_inside};
    use crate::tree::UIRect;

    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn anchor_fractions_cover_every_variant() {
        let cases = [
            (PinAnchor::Center, [0.5, 0.5]),
            (PinAnchor::Top, [0.5, 0.0]),
            (PinAnchor::Bottom, [0.5, 1.0]),
            (PinAnchor::Left, [0.0, 0.5]),
            (PinAnchor::Right, [1.0, 0.5]),
            (PinAnchor::TopLeft, [0.0, 0.0]),
            (PinAnchor::TopRight, [1.0, 0.0]),
            (PinAnchor::BottomLeft, [0.0, 1.0]),
            (PinAnchor::BottomRight, [1.0, 1.0]),
        ];
        for (anchor, expected) in cases {
            assert_eq!(anchor.fraction(), expected);
        }
        assert_eq!(PinAnchor::default(), PinAnchor::Center);
    }

    #[test]
    fn anchored_rect_places_the_anchor_point() {
        let bottom = anchored_rect([300.0, 100.0], [80.0, 40.0], PinAnchor::Bottom);
        close(bottom.x, 260.0);
        close(bottom.y, 60.0);
        assert_eq!((bottom.width, bottom.height), (80.0, 40.0));

        let top_left = anchored_rect([10.0, 20.0], [30.0, 40.0], PinAnchor::TopLeft);
        close(top_left.x, 10.0);
        close(top_left.y, 20.0);
    }

    #[test]
    fn clamp_rect_inside_keeps_rects_in_bounds() {
        let inside = UIRect {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 40.0,
        };
        assert_eq!(clamp_rect_inside(inside, [400.0, 400.0]), inside);

        let over = UIRect {
            x: 380.0,
            y: -5.0,
            width: 80.0,
            height: 40.0,
        };
        let clamped = clamp_rect_inside(over, [400.0, 400.0]);
        close(clamped.x, 320.0);
        close(clamped.y, 0.0);
        close(clamped.width, 80.0);
        close(clamped.height, 40.0);

        let oversized = UIRect {
            x: 50.0,
            y: 50.0,
            width: 500.0,
            height: 500.0,
        };
        let clamped = clamp_rect_inside(oversized, [400.0, 300.0]);
        close(clamped.x, 0.0);
        close(clamped.y, 0.0);
        close(clamped.width, 400.0);
        close(clamped.height, 300.0);
    }
}
