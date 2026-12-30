//! Coordinate conversion helper between world space and 2D canvas space.

/// Mapping between world coordinates and canvas pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasSpace {
    /// Canvas coordinate corresponding to world `(0.0, 0.0)`.
    pub origin: [f32; 2],
    /// Scale factor from world units to canvas pixels (must be finite and `> 0`).
    pub pixels_per_unit: f32,
    /// When `true`, positive world Y points up (inverted relative to canvas Y-down).
    pub y_up: bool,
}

impl CanvasSpace {
    /// Create a centered Y-down canvas mapping with `1.0` pixel per world unit.
    pub const fn default_canvas(width: f32, height: f32) -> Self {
        Self {
            origin: [width * 0.5, height * 0.5],
            pixels_per_unit: 1.0,
            y_up: false,
        }
    }

    /// Convert a world-space point into canvas pixels.
    pub fn world_to_canvas(&self, point: [f32; 2]) -> [f32; 2] {
        let ppu = self.safe_ppu();
        let ox = safe_coord(self.origin[0]);
        let oy = safe_coord(self.origin[1]);
        let px = safe_coord(point[0]);
        let py = safe_coord(point[1]);
        let cy = if self.y_up {
            oy - py * ppu
        } else {
            oy + py * ppu
        };
        [ox + px * ppu, cy]
    }

    /// Convert a canvas pixel coordinate into world space.
    pub fn canvas_to_world(&self, point: [f32; 2]) -> [f32; 2] {
        let ppu = self.safe_ppu();
        let ox = safe_coord(self.origin[0]);
        let oy = safe_coord(self.origin[1]);
        let px = safe_coord(point[0]);
        let py = safe_coord(point[1]);
        let wy = if self.y_up {
            (oy - py) / ppu
        } else {
            (py - oy) / ppu
        };
        [(px - ox) / ppu, wy]
    }

    /// Convert a world-space `(width, height)` extent into canvas pixels.
    pub fn size_to_canvas(&self, size: [f32; 2]) -> [f32; 2] {
        let ppu = self.safe_ppu();
        [safe_coord(size[0]) * ppu, safe_coord(size[1]) * ppu]
    }

    /// Convert a canvas pixel `(width, height)` extent into world units.
    pub fn size_to_world(&self, size: [f32; 2]) -> [f32; 2] {
        let ppu = self.safe_ppu();
        [safe_coord(size[0]) / ppu, safe_coord(size[1]) / ppu]
    }

    #[inline]
    fn safe_ppu(&self) -> f32 {
        if self.pixels_per_unit.is_finite() && self.pixels_per_unit > 0.0 {
            self.pixels_per_unit
        } else {
            1.0
        }
    }
}

#[inline]
fn safe_coord(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[cfg(test)]
#[path = "canvas_space_tests.rs"]
mod tests;
