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
        if !self.trauma.is_finite() {
            self.trauma = 0.0;
        }
        if amount.is_finite() && amount > 0.0 {
            self.trauma = (self.trauma + amount).clamp(0.0, 1.0);
        }
    }

    /// Set zoom multiplier clamped to `[min_zoom, max_zoom]`.
    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            let lo = if self.min_zoom.is_finite() {
                self.min_zoom.max(0.01)
            } else {
                0.01
            };
            let hi = if self.max_zoom.is_finite() {
                self.max_zoom.max(lo)
            } else {
                lo
            };
            self.zoom = zoom.clamp(lo, hi);
        }
    }

    /// Advance the rig one fixed step toward `target`.
    ///
    /// Non-finite targets or public configuration fields are ignored so a
    /// single bad value never poisons `focus`. Following moves along the
    /// deadzone excess with `dt`-consistent smoothing (`smoothing == 0.0` snaps
    /// immediately to the deadzone boundary).
    pub fn step(&mut self, target: [f32; 3], dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if self.focus.iter().all(|v| v.is_finite()) && target.iter().all(|v| v.is_finite()) {
            let deadzone = if self.deadzone.is_finite() {
                self.deadzone.max(0.0)
            } else {
                0.0
            };
            let smoothing = if self.smoothing.is_finite() {
                self.smoothing.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dx = target[0] - self.focus[0];
            let dy = target[1] - self.focus[1];
            let dz = target[2] - self.focus[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist.is_finite() && dist > deadzone && dist > 0.0 {
                let excess = (dist - deadzone).max(0.0) / dist;
                let alpha = if smoothing == 0.0 || smoothing >= 1.0 {
                    1.0
                } else {
                    (1.0 - (1.0 - smoothing).powf(dt * 60.0)).clamp(0.0, 1.0)
                };
                let next = [
                    self.focus[0] + dx * excess * alpha,
                    self.focus[1] + dy * excess * alpha,
                    self.focus[2] + dz * excess * alpha,
                ];
                if next.iter().all(|v| v.is_finite()) {
                    self.focus = next;
                }
            }
        }
        let trauma = if self.trauma.is_finite() {
            self.trauma.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.trauma = (trauma - dt * 1.5).max(0.0);
        let phase = if self.phase.is_finite() {
            self.phase
        } else {
            0.0
        };
        self.phase = (phase + dt * 47.0).rem_euclid(core::f32::consts::TAU);
    }

    fn shake_offset(&self) -> [f32; 3] {
        let trauma = if self.trauma.is_finite() {
            self.trauma.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let amp = if self.shake_amplitude.is_finite() {
            self.shake_amplitude
        } else {
            0.0
        };
        let phase = if self.phase.is_finite() {
            self.phase
        } else {
            0.0
        };
        let mag = trauma * trauma * amp;
        let (sx, _) = mp_core::sin_cos_rad(phase * 1.13);
        let (_, sy) = mp_core::sin_cos_rad(phase * 1.71);
        let (sz, _) = mp_core::sin_cos_rad(phase * 2.09);
        [sx * mag, sy * mag, sz * mag * 0.5]
    }

    fn sanitized_zoom(&self) -> f32 {
        if self.zoom.is_finite() {
            self.zoom.max(0.01)
        } else {
            1.0
        }
    }

    fn sanitized_focus(&self) -> [f32; 3] {
        if self.focus.iter().all(|v| v.is_finite()) {
            self.focus
        } else {
            [0.0; 3]
        }
    }

    /// Apply the rig's focus, zoomed offset, and deterministic shake to `camera`.
    pub fn apply_to_camera(&self, camera: &mut Camera3D) {
        let shake = self.shake_offset();
        let z = self.sanitized_zoom();
        let focus = self.sanitized_focus();
        let offset = if self.offset.iter().all(|v| v.is_finite()) {
            self.offset
        } else {
            [0.0; 3]
        };
        camera.target = [
            focus[0] + shake[0],
            focus[1] + shake[1],
            focus[2] + shake[2],
        ];
        camera.eye = [
            camera.target[0] + offset[0] * z,
            camera.target[1] + offset[1] * z,
            camera.target[2] + offset[2] * z,
        ];
    }

    /// Compose the rig's smoothed focus, zoom, and shake with a 3rd-person
    /// [`crate::spring_arm::SpringArm3D`] and write the resolved view into `camera`.
    pub fn apply_spring_arm(
        &self,
        arm: &crate::spring_arm::SpringArm3D,
        occluders: &[mp_core::Aabb3],
        camera: &mut Camera3D,
    ) {
        let shake = self.shake_offset();
        let focus = self.sanitized_focus();
        let z = self.sanitized_zoom();
        let pivot = [
            focus[0] + shake[0],
            focus[1] + shake[1],
            focus[2] + shake[2],
        ];
        let mut scaled = *arm;
        scaled.arm_length *= z;
        scaled.min_arm_length *= z;
        scaled.apply_to_camera(pivot, occluders, camera);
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

    #[test]
    fn non_finite_target_never_poisons_focus() {
        let mut rig = Camera3DRig::new([1.0, 2.0, 3.0], [0.0, 4.0, 8.0]);
        rig.step([f32::NAN, 0.0, 0.0], 1.0 / 60.0);
        rig.step([f32::INFINITY, 0.0, 0.0], 1.0 / 60.0);
        assert_eq!(rig.focus, [1.0, 2.0, 3.0]);
        assert!(rig.phase.is_finite());
    }

    #[test]
    fn deadzone_excess_and_smoothing_zero_snap() {
        let mut rig = Camera3DRig::new([0.0; 3], [0.0, 4.0, 8.0]);
        rig.deadzone = 2.0;
        rig.smoothing = 0.0;
        rig.step([1.5, 0.0, 0.0], 1.0 / 60.0);
        assert_eq!(rig.focus, [0.0; 3]);
        rig.step([10.0, 0.0, 0.0], 1.0 / 60.0);
        assert!((rig.focus[0] - 8.0).abs() < 1e-5, "{:?}", rig.focus);
    }

    #[test]
    fn smoothing_is_dt_consistent() {
        let mut a = Camera3DRig::new([0.0; 3], [0.0, 4.0, 8.0]);
        let mut b = Camera3DRig::new([0.0; 3], [0.0, 4.0, 8.0]);
        a.step([10.0, 0.0, 0.0], 1.0 / 30.0);
        b.step([10.0, 0.0, 0.0], 1.0 / 60.0);
        b.step([10.0, 0.0, 0.0], 1.0 / 60.0);
        assert!(
            (a.focus[0] - b.focus[0]).abs() < 1e-4,
            "{} vs {}",
            a.focus[0],
            b.focus[0]
        );
    }
}
