//! Deterministic zero-allocation 3D camera rig mirroring 2D `CameraRig`.

use crate::camera::Camera3D;

/// Deterministic fixed-step 3D camera rig with target follow, smoothing, deadzone,
/// zoom bounds, and trauma shake.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera3DRig {
    /// Current rig focus point in world space.
    pub focus: [f32; 3],
    /// Offset from `focus` to the camera eye position.
    pub offset: [f32; 3],
    /// Distance multiplier applied to `offset`.
    pub zoom: f32,
    /// Minimum allowed zoom multiplier.
    pub min_zoom: f32,
    /// Maximum allowed zoom multiplier.
    pub max_zoom: f32,
    /// Exponential smoothing factor in `[0, 1]` (higher = snappier).
    pub smoothing: f32,
    /// Spherical deadzone radius around `focus` before following starts.
    pub deadzone: f32,
    /// Current shake trauma in `[0, 1]`.
    pub trauma: f32,
    /// Maximum translational shake amplitude in world units.
    pub shake_amplitude: f32,
    /// Deterministic shake phase accumulator.
    phase: f32,
}

impl Default for Camera3DRig {
    fn default() -> Self {
        Self::new([0.0, 0.0, 0.0], [0.0, 6.0, 12.0])
    }
}

impl Camera3DRig {
    /// Create a new 3D camera rig centered on `focus` with eye `offset`.
    pub fn new(focus: [f32; 3], offset: [f32; 3]) -> Self {
        Self {
            focus,
            offset,
            zoom: 1.0,
            min_zoom: 0.25,
            max_zoom: 4.0,
            smoothing: 0.15,
            deadzone: 0.0,
            trauma: 0.0,
            shake_amplitude: 0.5,
            phase: 0.0,
        }
    }

    /// Add shake trauma clamped to `[0, 1]`.
    pub fn add_trauma(&mut self, amount: f32) {
        if amount.is_finite() && amount > 0.0 {
            self.trauma = (self.trauma + amount).clamp(0.0, 1.0);
        }
    }

    /// Set zoom multiplier clamped to `[min_zoom, max_zoom]`.
    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            let lo = self.min_zoom.max(0.01);
            let hi = self.max_zoom.max(lo);
            self.zoom = zoom.clamp(lo, hi);
        }
    }

    /// Advance the rig one fixed step toward `target`.
    pub fn step(&mut self, target: [f32; 3], dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let dx = target[0] - self.focus[0];
        let dy = target[1] - self.focus[1];
        let dz = target[2] - self.focus[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > self.deadzone {
            let alpha = self.smoothing.clamp(0.0, 1.0);
            self.focus[0] += dx * alpha;
            self.focus[1] += dy * alpha;
            self.focus[2] += dz * alpha;
        }
        self.trauma = (self.trauma - dt * 1.5).max(0.0);
        self.phase += dt * 47.0;
    }

    /// Apply the rig's focus, zoomed offset, and deterministic shake to `camera`.
    pub fn apply_to_camera(&self, camera: &mut Camera3D) {
        let mag = self.trauma * self.trauma * self.shake_amplitude;
        let sx = (self.phase * 1.13).sin() * mag;
        let sy = (self.phase * 1.71).cos() * mag;
        let sz = (self.phase * 2.09).sin() * mag * 0.5;
        let z = self.zoom.max(0.01);
        camera.target = [self.focus[0] + sx, self.focus[1] + sy, self.focus[2] + sz];
        camera.eye = [
            camera.target[0] + self.offset[0] * z,
            camera.target[1] + self.offset[1] * z,
            camera.target[2] + self.offset[2] * z,
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_follows_target_respects_zoom_and_decays_trauma() {
        let mut rig = Camera3DRig::new([0.0; 3], [0.0, 4.0, 8.0]);
        rig.set_zoom(10.0);
        assert_eq!(rig.zoom, 4.0);
        rig.add_trauma(0.8);
        rig.step([10.0, 0.0, 0.0], 1.0 / 60.0);
        assert!(rig.focus[0] > 0.0);
        assert!(rig.trauma < 0.8);
        let mut cam = Camera3D::new([0.0; 3], [0.0; 3], [0.0, 1.0, 0.0], 1.0, 0.1, 100.0);
        rig.apply_to_camera(&mut cam);
        assert!(cam.eye[1] > cam.target[1]);
    }
}
