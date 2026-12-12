//! Shared logical-canvas camera projection and its exact inverse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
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
    pub fn centered_on(canvas: (u32, u32)) -> Self {
        Self {
            x: canvas.0.max(1) as f32 * 0.5,
            y: canvas.1.max(1) as f32 * 0.5,
            ..Self::default()
        }
    }
    pub fn screen_to_world(self, screen_px: [f32; 2], canvas: [f32; 2]) -> [f32; 2] {
        let (s, c) = mp_core::sin_cos_rad(self.rotation_rad);
        let z = self.zoom.max(0.01_f32.next_up());
        let x = (screen_px[0] - canvas[0].max(1.) * 0.5) / z;
        let y = (screen_px[1] - canvas[1].max(1.) * 0.5) / z;
        [self.x + c * x - s * y, self.y + s * x + c * y]
    }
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
