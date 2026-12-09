//! GPU scissor rectangles.
//!
//! `wgpu` scissor state belongs to a render pass, so callers submit one batch
//! per scissor rectangle. [`ScissorRect`] converts a UI rectangle into the
//! integer, target-clamped pixels that `set_scissor_rect` expects.

use crate::ViewportRect;
use crate::ui::UIRect;

/// Integer pixel rectangle used for scissor clipping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScissorRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl ScissorRect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Convert a canvas-space rectangle into target pixels.
    ///
    /// Returns `None` when the rectangle is empty or fully outside the target.
    /// `viewport` maps canvas coordinates onto the surface, exactly like the
    /// quad pass does.
    pub fn from_rect(
        rect: UIRect,
        viewport: Option<ViewportRect>,
        canvas: (u32, u32),
        target: (u32, u32),
    ) -> Option<Self> {
        if rect.width <= 0.0 || rect.height <= 0.0 || target.0 == 0 || target.1 == 0 {
            return None;
        }
        let (scale_x, scale_y, origin_x, origin_y) = match viewport {
            Some(view) => (
                view.width / (canvas.0.max(1) as f32),
                view.height / (canvas.1.max(1) as f32),
                view.x,
                view.y,
            ),
            None => (1.0, 1.0, 0.0, 0.0),
        };

        let left = origin_x + rect.x * scale_x;
        let top = origin_y + rect.y * scale_y;
        let right = left + rect.width * scale_x;
        let bottom = top + rect.height * scale_y;

        let x0 = left.max(0.0).min(target.0 as f32);
        let y0 = top.max(0.0).min(target.1 as f32);
        let x1 = right.max(0.0).min(target.0 as f32);
        let y1 = bottom.max(0.0).min(target.1 as f32);
        let width = (x1 - x0).floor() as u32;
        let height = (y1 - y0).floor() as u32;
        if width == 0 || height == 0 {
            return None;
        }
        Some(Self {
            x: x0.floor() as u32,
            y: y0.floor() as u32,
            width,
            height,
        })
    }

    /// Every pixel of the target.
    pub fn full(target: (u32, u32)) -> Self {
        Self::new(0, 0, target.0.max(1), target.1.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Option<ViewportRect> {
        Some(ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 1080.0,
            height: 2400.0,
        })
    }

    #[test]
    fn identical_canvas_maps_one_to_one() {
        let rect = UIRect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        };
        assert_eq!(
            ScissorRect::from_rect(rect, view(), (1080, 2400), (1080, 2400)),
            Some(ScissorRect::new(10, 20, 100, 50))
        );
    }

    #[test]
    fn rectangles_are_clamped_to_the_target() {
        let rect = UIRect {
            x: -20.0,
            y: -10.0,
            width: 200.0,
            height: 100.0,
        };
        assert_eq!(
            ScissorRect::from_rect(rect, view(), (1080, 2400), (100, 50)),
            Some(ScissorRect::new(0, 0, 100, 50))
        );
    }

    #[test]
    fn empty_or_outside_rectangles_return_none() {
        let empty = UIRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 10.0,
        };
        assert_eq!(
            ScissorRect::from_rect(empty, view(), (1080, 2400), (1080, 2400)),
            None
        );
        let outside = UIRect {
            x: 2000.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        assert_eq!(
            ScissorRect::from_rect(outside, view(), (1080, 2400), (1080, 2400)),
            None
        );
    }

    #[test]
    fn full_covers_the_target() {
        assert_eq!(
            ScissorRect::full((320, 200)),
            ScissorRect::new(0, 0, 320, 200)
        );
    }
}
