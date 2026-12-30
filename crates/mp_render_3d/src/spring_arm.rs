//! Deterministic zero-allocation 3rd-person spring-arm orbit and cover collision.

use crate::camera::Camera3D;

/// Pitch safety margin keeping the arm strictly inside `(-PI / 2, PI / 2)`.
const MAX_ABS_PITCH: f32 = core::f32::consts::FRAC_PI_2 - 0.01;

/// Deterministic 3rd-person spring-arm camera controller with orbit angles,
/// over-the-shoulder local offset, and cover [`mp_core::Aabb3`] pullback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringArm3D {
    /// Horizontal orbit angle (radians), wrapped into `[0, TAU)`.
    pub yaw: f32,
    /// Vertical orbit angle (radians), clamped inside `[min_pitch, max_pitch]`.
    pub pitch: f32,
    /// Lower pitch clamp (radians), capped above `-PI / 2`.
    pub min_pitch: f32,
    /// Upper pitch clamp (radians), capped below `+PI / 2`.
    pub max_pitch: f32,
    /// Desired distance from the shoulder-offset target to the camera eye.
    pub arm_length: f32,
    /// Minimum allowed eye distance after cover collision pullback.
    pub min_arm_length: f32,
    /// Local `[right, up, forward]` offset applied to the pivot before sweeping.
    pub shoulder_offset: [f32; 3],
    /// Safety clearance pulled forward from the nearest occluder hit.
    pub collision_margin: f32,
}

impl Default for SpringArm3D {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: -0.25,
            min_pitch: -1.35,
            max_pitch: 1.35,
            arm_length: 6.0,
            min_arm_length: 0.5,
            shoulder_offset: [0.0, 1.5, 0.0],
            collision_margin: 0.25,
        }
    }
}

impl SpringArm3D {
    /// Create a spring arm with the requested unobstructed `arm_length`.
    ///
    /// Non-finite or negative lengths fall back to `0.0`.
    pub fn new(arm_length: f32) -> Self {
        let len = if arm_length.is_finite() && arm_length >= 0.0 {
            arm_length
        } else {
            0.0
        };
        let mut arm = Self {
            arm_length: len,
            ..Self::default()
        };
        if arm.min_arm_length > len {
            arm.min_arm_length = len;
        }
        arm
    }

    fn pitch_bounds(&self) -> (f32, f32) {
        let raw_lo = if self.min_pitch.is_finite() {
            self.min_pitch
        } else {
            -MAX_ABS_PITCH
        };
        let raw_hi = if self.max_pitch.is_finite() {
            self.max_pitch
        } else {
            MAX_ABS_PITCH
        };
        let lo = raw_lo.clamp(-MAX_ABS_PITCH, MAX_ABS_PITCH);
        let hi = raw_hi.clamp(lo, MAX_ABS_PITCH);
        (lo, hi)
    }

    fn sanitized_angles(&self) -> (f32, f32) {
        let yaw = if self.yaw.is_finite() {
            self.yaw.rem_euclid(core::f32::consts::TAU)
        } else {
            0.0
        };
        let (lo, hi) = self.pitch_bounds();
        let pitch = if self.pitch.is_finite() {
            self.pitch.clamp(lo, hi)
        } else {
            0.0_f32.clamp(lo, hi)
        };
        (yaw, pitch)
    }

    /// Return the orthonormal right-handed `(right, up, forward)` basis computed
    /// via portable [`mp_core::sin_cos_rad`].
    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let (yaw, pitch) = self.sanitized_angles();
        let (sin_y, cos_y) = mp_core::sin_cos_rad(yaw);
        let (sin_p, cos_p) = mp_core::sin_cos_rad(pitch);
        let right = [cos_y, 0.0, sin_y];
        let forward = [sin_y * cos_p, sin_p, -cos_y * cos_p];
        let up = [-sin_y * sin_p, cos_p, cos_y * sin_p];
        (right, up, forward)
    }

    /// Apply look deltas scaled by `sensitivity`, wrapping `yaw` via
    /// `rem_euclid(TAU)` and clamping `pitch` safely inside `(-PI/2, PI/2)`.
    ///
    /// Non-finite deltas or sensitivity are ignored without mutating state.
    pub fn apply_look_delta(&mut self, dx: f32, dy: f32, sensitivity: f32) {
        if !dx.is_finite() || !dy.is_finite() || !sensitivity.is_finite() {
            return;
        }
        let (yaw, pitch) = self.sanitized_angles();
        let (lo, hi) = self.pitch_bounds();
        let next_yaw = yaw + dx * sensitivity;
        let next_pitch = pitch + dy * sensitivity;
        if next_yaw.is_finite() {
            self.yaw = next_yaw.rem_euclid(core::f32::consts::TAU);
        }
        if next_pitch.is_finite() {
            self.pitch = next_pitch.clamp(lo, hi);
        }
    }

    /// Resolve the camera `(eye, target)` around `pivot`, applying
    /// `shoulder_offset` and pulling forward along the arm ray when any
    /// occluder in `occluders` blocks the line of sight.
    ///
    /// Performs zero heap allocations and sanitizes non-finite inputs.
    pub fn resolve_eye(
        &self,
        pivot: [f32; 3],
        occluders: &[mp_core::Aabb3],
    ) -> ([f32; 3], [f32; 3]) {
        let pivot = if pivot.iter().all(|v| v.is_finite()) {
            pivot
        } else {
            [0.0; 3]
        };
        let sx = finite_or_zero(self.shoulder_offset[0]);
        let sy = finite_or_zero(self.shoulder_offset[1]);
        let sz = finite_or_zero(self.shoulder_offset[2]);
        let arm_length = if self.arm_length.is_finite() && self.arm_length >= 0.0 {
            self.arm_length
        } else {
            0.0
        };
        let min_arm = if self.min_arm_length.is_finite() && self.min_arm_length >= 0.0 {
            self.min_arm_length.min(arm_length)
        } else {
            0.0
        };
        let margin = if self.collision_margin.is_finite() && self.collision_margin >= 0.0 {
            self.collision_margin
        } else {
            0.0
        };

        let (right, up, forward) = self.basis();
        let target = [
            pivot[0] + right[0] * sx + up[0] * sy + forward[0] * sz,
            pivot[1] + right[1] * sx + up[1] * sy + forward[1] * sz,
            pivot[2] + right[2] * sx + up[2] * sy + forward[2] * sz,
        ];
        let arm_dir = [-forward[0], -forward[1], -forward[2]];
        let mut dist = arm_length;

        if arm_length > 0.0 && !occluders.is_empty() {
            let ray = mp_core::Ray3 {
                origin: target,
                dir: arm_dir,
                max_distance: arm_length,
            };
            let mut nearest_t: Option<f32> = None;
            for aabb in occluders {
                if let Some(hit) = mp_core::ray_aabb(&ray, aabb) {
                    nearest_t = Some(match nearest_t {
                        Some(prev) => prev.min(hit.t),
                        None => hit.t,
                    });
                }
            }
            if let Some(hit_t) = nearest_t {
                dist = (hit_t - margin).clamp(min_arm, arm_length);
            }
        }

        let eye = [
            target[0] + arm_dir[0] * dist,
            target[1] + arm_dir[1] * dist,
            target[2] + arm_dir[2] * dist,
        ];
        (eye, target)
    }

    /// Resolve `(eye, target)` and write them into `camera` with Y-up.
    pub fn apply_to_camera(
        &self,
        pivot: [f32; 3],
        occluders: &[mp_core::Aabb3],
        camera: &mut Camera3D,
    ) {
        let (eye, target) = self.resolve_eye(pivot, occluders);
        camera.eye = eye;
        camera.target = target;
        camera.up = [0.0, 1.0, 0.0];
    }
}

#[inline]
fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
#[path = "spring_arm_tests.rs"]
mod tests;
