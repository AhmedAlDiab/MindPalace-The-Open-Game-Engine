//! Letterboxed viewport fitting and canvas coordinate mapping for browser input.

/// Logical viewport rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewportBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Fit a content rectangle with `content_aspect` (width / height) inside `(width, height)`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn fit_viewport_box(width: u32, height: u32, content_aspect: f32) -> ViewportBox {
    let width = width as f32;
    let height = height.max(1) as f32;
    let aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let window_aspect = width / height;
    if window_aspect > aspect {
        let content_width = height * aspect;
        ViewportBox {
            x: (width - content_width) * 0.5,
            y: 0.0,
            width: content_width,
            height,
        }
    } else {
        let content_height = width / aspect;
        ViewportBox {
            x: 0.0,
            y: (height - content_height) * 0.5,
            width,
            height: content_height,
        }
    }
}

/// Layout state used to convert canvas physical pixels into logical touches.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CanvasMapping {
    pub physical: [u32; 2],
    pub viewport: ViewportBox,
    pub canvas_size: [f32; 2],
}

impl CanvasMapping {
    pub(crate) fn new(physical: [u32; 2], viewport: ViewportBox, canvas_size: [f32; 2]) -> Self {
        Self {
            physical,
            viewport,
            canvas_size,
        }
    }

    /// Map a canvas-local physical pixel point through the letterboxed viewport.
    pub(crate) fn map_physical(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        map_through_viewport(self.physical, self.viewport, self.canvas_size, x, y)
    }

    /// Map a queued pointer sample using the backing-store dimensions recorded with it.
    pub(crate) fn map_for_backing(
        &self,
        backing_size: [u32; 2],
        physical: [f32; 2],
    ) -> Option<[f32; 2]> {
        if backing_size[0] > 0 && backing_size[1] > 0 && backing_size != self.physical {
            let aspect = self.canvas_size[0] / self.canvas_size[1].max(1.0);
            let recorded_vp = fit_viewport_box(backing_size[0], backing_size[1], aspect);
            return map_through_viewport(
                backing_size,
                recorded_vp,
                self.canvas_size,
                physical[0],
                physical[1],
            );
        }
        self.map_physical(physical[0], physical[1])
    }
}

fn map_through_viewport(
    physical: [u32; 2],
    viewport: ViewportBox,
    canvas_size: [f32; 2],
    x: f32,
    y: f32,
) -> Option<[f32; 2]> {
    if physical[0] == 0
        || physical[1] == 0
        || !x.is_finite()
        || !y.is_finite()
        || !viewport.x.is_finite()
        || !viewport.y.is_finite()
        || !viewport.width.is_finite()
        || !viewport.height.is_finite()
        || viewport.width <= 0.0
        || viewport.height <= 0.0
        || !canvas_size[0].is_finite()
        || !canvas_size[1].is_finite()
        || canvas_size[0] <= 0.0
        || canvas_size[1] <= 0.0
    {
        return None;
    }
    let lx = (x - viewport.x) / viewport.width * canvas_size[0];
    let ly = (y - viewport.y) / viewport.height * canvas_size[1];
    if !lx.is_finite() || !ly.is_finite() {
        return None;
    }
    Some([lx.clamp(0.0, canvas_size[0]), ly.clamp(0.0, canvas_size[1])])
}
