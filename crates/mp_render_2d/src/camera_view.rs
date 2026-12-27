//! Shared logical-canvas camera projection and its exact inverse.
#[derive(Clone, Copy, Debug, PartialEq)]
/// Camera view.
pub struct CameraView {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Zoom.
    pub zoom: f32,
    /// Rotation in radians.
    pub rotation_rad: f32,
}
impl Default for CameraView {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            zoom: 1.,
            rotation_rad: 0.,
        }
    }
}
impl CameraView {
    /// Centered on.
    pub fn centered_on(canvas: (u32, u32)) -> Self {
        Self {
            x: canvas.0.max(1) as f32 * 0.5,
            y: canvas.1.max(1) as f32 * 0.5,
            ..Self::default()
        }
    }
    /// Fit a `design`-space frame into `canvas`, centering the design-space
    /// midpoint with letterbox/pillarbox margins.
    ///
    /// The camera midpoint sits at the design-space center and the zoom is the
    /// smaller of the horizontal and vertical scale factors, so a matching
    /// aspect ratio fills the canvas while a mismatched one produces
    /// letterbox or pillarbox margins. No shader or uniform changes are
    /// involved: `ViewportUniform::new` already centers on `canvas / 2`.
    pub fn fit_design(design: (u32, u32), canvas: (u32, u32)) -> Self {
        let dw = design.0.max(1) as f32;
        let dh = design.1.max(1) as f32;
        let cw = canvas.0.max(1) as f32;
        let ch = canvas.1.max(1) as f32;
        Self {
            x: dw * 0.5,
            y: dh * 0.5,
            zoom: (cw / dw).min(ch / dh).max(0.01_f32.next_up()),
            rotation_rad: 0.0,
        }
    }
    /// Screen to world.
    pub fn screen_to_world(self, screen_px: [f32; 2], canvas: [f32; 2]) -> [f32; 2] {
        let (s, c) = mp_core::sin_cos_rad(self.rotation_rad);
        let z = self.zoom.max(0.01_f32.next_up());
        let x = (screen_px[0] - canvas[0].max(1.) * 0.5) / z;
        let y = (screen_px[1] - canvas[1].max(1.) * 0.5) / z;
        [self.x + c * x - s * y, self.y + s * x + c * y]
    }
    /// World to screen.
    pub fn world_to_screen(self, world: [f32; 2], canvas: [f32; 2]) -> [f32; 2] {
        let (s, c) = mp_core::sin_cos_rad(self.rotation_rad);
        let z = self.zoom.max(0.01_f32.next_up());
        let x = world[0] - self.x;
        let y = world[1] - self.y;
        [
            canvas[0].max(1.) * 0.5 + (c * x + s * y) * z,
            canvas[1].max(1.) * 0.5 + (-s * x + c * y) * z,
        ]
    }
}

#[cfg(test)]
mod tests {
    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-3,
            "expected {expected}, got {actual}"
        );
    }

    use super::CameraView;

    #[test]
    fn fit_design_centers_a_square_design_in_a_wide_canvas() {
        let camera = CameraView::fit_design((64, 64), (192, 128));
        close(camera.zoom, 2.0);
        close(camera.x, 32.0);
        close(camera.y, 32.0);
        let left = camera.world_to_screen([0.0, 0.0], [192.0, 128.0]);
        close(left[0], 32.0);
        close(left[1], 0.0);
        let right = camera.world_to_screen([64.0, 64.0], [192.0, 128.0]);
        close(right[0], 160.0);
        close(right[1], 128.0);
        close(left[0], 192.0 - right[0]);
    }

    #[test]
    fn fit_design_clamps_degenerate_inputs() {
        let degenerate = CameraView::fit_design((0, 0), (0, 0));
        close(degenerate.x, 0.5);
        close(degenerate.y, 0.5);
        assert!(degenerate.zoom.is_finite());
        assert!(degenerate.zoom >= 0.01);

        let huge = CameraView::fit_design((10_000_000, 10_000_000), (0, 0));
        assert!(huge.zoom.is_finite());
        assert!(huge.zoom >= 0.01);
    }

    #[test]
    fn fit_design_preserves_default_rotation_and_fields() {
        let camera = CameraView::fit_design((128, 64), (128, 192));
        close(camera.x, 64.0);
        close(camera.y, 32.0);
        close(camera.zoom, 1.0);
        close(camera.rotation_rad, 0.0);
        let top_left = camera.world_to_screen([0.0, 0.0], [128.0, 192.0]);
        close(top_left[0], 0.0);
        close(top_left[1], 64.0);
        let bottom_right = camera.world_to_screen([128.0, 64.0], [128.0, 192.0]);
        close(bottom_right[0], 128.0);
        close(bottom_right[1], 128.0);
    }
}
