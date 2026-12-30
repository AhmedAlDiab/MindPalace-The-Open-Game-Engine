//! Deterministic, zero-allocation skeletal & morph-weight animation sampling.

use mp_core::Quat;

use crate::skinning::SkeletonPose3D;

/// Target property driven by an [`AnimationChannel3D`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChannelPath3D {
    /// Translation variant.
    Translation = 0,
    /// Rotation variant.
    Rotation = 1,
    /// Scale variant.
    Scale = 2,
    /// Morph weights variant.
    MorphWeights = 3,
}

impl ChannelPath3D {
    /// Construct from u8.
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::Translation),
            1 => Ok(Self::Rotation),
            2 => Ok(Self::Scale),
            3 => Ok(Self::MorphWeights),
            _ => Err(format!("invalid animation channel path {v}")),
        }
    }
}

/// Keyframe interpolation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Interpolation3D {
    /// Step variant.
    Step = 0,
    /// Linear variant.
    Linear = 1,
    /// Cubic spline variant.
    CubicSpline = 2,
}

impl Interpolation3D {
    /// Construct from u8.
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::Step),
            1 => Ok(Self::Linear),
            2 => Ok(Self::CubicSpline),
            _ => Err(format!("invalid animation interpolation {v}")),
        }
    }
}

/// One sampled animation track.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationChannel3D {
    /// Target index.
    pub target_index: u16,
    /// Path.
    pub path: ChannelPath3D,
    /// Interpolation.
    pub interpolation: Interpolation3D,
    /// Times.
    pub times: Vec<f32>,
    /// Values.
    pub values: Vec<f32>,
}

impl AnimationChannel3D {
    /// Declared morph target stride inferred from `values.len()` and `times.len()`.
    ///
    /// Returns `0` for non-morph channels or empty timestamp arrays.
    pub fn morph_target_count(&self) -> usize {
        if self.path != ChannelPath3D::MorphWeights || self.times.is_empty() {
            return 0;
        }
        let mult = if self.interpolation == Interpolation3D::CubicSpline {
            3
        } else {
            1
        };
        let denom = self.times.len().saturating_mul(mult);
        self.values.len().checked_div(denom).unwrap_or(0)
    }
}

/// One named animation clip containing multiple channels.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationClip3D {
    /// Name.
    pub name: String,
    /// Duration in seconds.
    pub duration_secs: f32,
    /// Channels.
    pub channels: Vec<AnimationChannel3D>,
}

/// Lightweight playback cursor for an [`AnimationClip3D`].
#[derive(Clone, Copy, Debug, Default)]
pub struct AnimationPlayer3D {
    /// Time in seconds.
    pub time_secs: f32,
    /// Speed.
    pub speed: f32,
    /// Whether looping is enabled.
    pub looping: bool,
}

impl AnimationPlayer3D {
    /// Create a new instance.
    pub const fn new(speed: f32, looping: bool) -> Self {
        Self {
            time_secs: 0.0,
            speed,
            looping,
        }
    }

    /// Advance.
    pub fn advance(&mut self, dt_secs: f32, duration_secs: f32) {
        if duration_secs <= 0.0 {
            self.time_secs = 0.0;
            return;
        }
        let next = self.time_secs + dt_secs * self.speed;
        self.time_secs = if self.looping {
            next.rem_euclid(duration_secs)
        } else {
            next.clamp(0.0, duration_secs)
        };
    }
}

/// Sample `clip` at `time_secs` into `pose` and `morph_weights` with **0 heap allocs**.
pub fn sample_clip_into(
    clip: &AnimationClip3D,
    time_secs: f32,
    looping: bool,
    pose: &mut SkeletonPose3D,
    morph_weights: &mut [f32],
) {
    let t = if clip.duration_secs <= 0.0 {
        0.0
    } else if looping {
        time_secs.rem_euclid(clip.duration_secs)
    } else {
        time_secs.clamp(0.0, clip.duration_secs)
    };
    for ch in &clip.channels {
        if ch.times.is_empty() {
            continue;
        }
        let (i0, i1, alpha) = find_keyframe(&ch.times, t);
        let interp_alpha = if ch.interpolation == Interpolation3D::Step {
            0.0
        } else {
            alpha
        };
        let dt = (ch.times[i1] - ch.times[i0]).max(0.0);
        let is_cubic = ch.interpolation == Interpolation3D::CubicSpline && i0 != i1;
        let target = ch.target_index as usize;
        match ch.path {
            ChannelPath3D::Translation if target < pose.translations.len() => {
                pose.translations[target] = if is_cubic {
                    hermite_vec3(&ch.values, i0, i1, alpha, dt)
                } else {
                    lerp_vec3(&ch.values, i0, i1, interp_alpha)
                };
            }
            ChannelPath3D::Scale if target < pose.scales.len() => {
                pose.scales[target] = if is_cubic {
                    hermite_vec3(&ch.values, i0, i1, alpha, dt)
                } else {
                    lerp_vec3(&ch.values, i0, i1, interp_alpha)
                };
            }
            ChannelPath3D::Rotation if target < pose.rotations.len() => {
                pose.rotations[target] = if is_cubic {
                    hermite_quat(&ch.values, i0, i1, alpha, dt)
                } else {
                    slerp_quat(&ch.values, i0, i1, interp_alpha)
                };
            }
            ChannelPath3D::MorphWeights if !morph_weights.is_empty() => {
                let stride = ch.morph_target_count();
                if stride == 0 {
                    continue;
                }
                let count = morph_weights.len().min(stride);
                if is_cubic {
                    let v0 = (i0 * 3 + 1) * stride;
                    let o0 = (i0 * 3 + 2) * stride;
                    let in1 = (i1 * 3) * stride;
                    let v1 = (i1 * 3 + 1) * stride;
                    let (h00, h10, h01, h11) = hermite_basis(alpha);
                    for (w_idx, slot) in morph_weights[..count].iter_mut().enumerate() {
                        let p0 = ch.values.get(v0 + w_idx).copied().unwrap_or(0.0);
                        let m0 = ch.values.get(o0 + w_idx).copied().unwrap_or(0.0) * dt;
                        let p1 = ch.values.get(v1 + w_idx).copied().unwrap_or(p0);
                        let m1 = ch.values.get(in1 + w_idx).copied().unwrap_or(0.0) * dt;
                        *slot = h00 * p0 + h10 * m0 + h01 * p1 + h11 * m1;
                    }
                } else {
                    let base = |i: usize| {
                        if ch.interpolation == Interpolation3D::CubicSpline {
                            (i * 3 + 1) * stride
                        } else {
                            i * stride
                        }
                    };
                    let b0 = base(i0);
                    let b1 = base(i1);
                    for (w_idx, slot) in morph_weights[..count].iter_mut().enumerate() {
                        let a = ch.values.get(b0 + w_idx).copied().unwrap_or(0.0);
                        let b = ch.values.get(b1 + w_idx).copied().unwrap_or(a);
                        *slot = a + (b - a) * interp_alpha;
                    }
                }
            }
            _ => {}
        }
    }
}

fn find_keyframe(times: &[f32], t: f32) -> (usize, usize, f32) {
    let last = times.len() - 1;
    if t <= times[0] {
        return (0, 0, 0.0);
    }
    if t >= times[last] {
        return (last, last, 0.0);
    }
    // Deterministic binary search.
    let mut lo = 0usize;
    let mut hi = last;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if times[mid].total_cmp(&t).is_le() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let span = times[hi] - times[lo];
    let alpha = if span > 1e-8 {
        ((t - times[lo]) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (lo, hi, alpha)
}

fn hermite_basis(t: f32) -> (f32, f32, f32, f32) {
    let t2 = t * t;
    let t3 = t2 * t;
    (
        2.0 * t3 - 3.0 * t2 + 1.0,
        t3 - 2.0 * t2 + t,
        -2.0 * t3 + 3.0 * t2,
        t3 - t2,
    )
}

fn hermite_vec3(values: &[f32], i0: usize, i1: usize, t: f32, dt: f32) -> [f32; 3] {
    let v0 = (i0 * 3 + 1) * 3;
    let o0 = (i0 * 3 + 2) * 3;
    let in1 = (i1 * 3) * 3;
    let v1 = (i1 * 3 + 1) * 3;
    let (h00, h10, h01, h11) = hermite_basis(t);
    let get = |idx: usize| values.get(idx).copied().unwrap_or(0.0);
    [
        h00 * get(v0) + h10 * get(o0) * dt + h01 * get(v1) + h11 * get(in1) * dt,
        h00 * get(v0 + 1) + h10 * get(o0 + 1) * dt + h01 * get(v1 + 1) + h11 * get(in1 + 1) * dt,
        h00 * get(v0 + 2) + h10 * get(o0 + 2) * dt + h01 * get(v1 + 2) + h11 * get(in1 + 2) * dt,
    ]
}

fn hermite_quat(values: &[f32], i0: usize, i1: usize, t: f32, dt: f32) -> [f32; 4] {
    let v0 = (i0 * 3 + 1) * 4;
    let o0 = (i0 * 3 + 2) * 4;
    let in1 = (i1 * 3) * 4;
    let v1 = (i1 * 3 + 1) * 4;
    let (h00, h10, h01, h11) = hermite_basis(t);
    let get = |idx: usize| values.get(idx).copied().unwrap_or(0.0);
    let q = [
        h00 * get(v0) + h10 * get(o0) * dt + h01 * get(v1) + h11 * get(in1) * dt,
        h00 * get(v0 + 1) + h10 * get(o0 + 1) * dt + h01 * get(v1 + 1) + h11 * get(in1 + 1) * dt,
        h00 * get(v0 + 2) + h10 * get(o0 + 2) * dt + h01 * get(v1 + 2) + h11 * get(in1 + 2) * dt,
        h00 * get(v0 + 3) + h10 * get(o0 + 3) * dt + h01 * get(v1 + 3) + h11 * get(in1 + 3) * dt,
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-8 {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn lerp_vec3(values: &[f32], i0: usize, i1: usize, alpha: f32) -> [f32; 3] {
    let a0 = i0 * 3;
    let a1 = i1 * 3;
    let get = |idx: usize| values.get(idx).copied().unwrap_or(0.0);
    [
        get(a0) + (get(a1) - get(a0)) * alpha,
        get(a0 + 1) + (get(a1 + 1) - get(a0 + 1)) * alpha,
        get(a0 + 2) + (get(a1 + 2) - get(a0 + 2)) * alpha,
    ]
}

fn slerp_quat(values: &[f32], i0: usize, i1: usize, alpha: f32) -> [f32; 4] {
    let a0 = i0 * 4;
    let a1 = i1 * 4;
    let get = |idx: usize| values.get(idx).copied().unwrap_or(0.0);
    let q0 = Quat::from_xyzw(get(a0), get(a0 + 1), get(a0 + 2), get(a0 + 3)).normalize();
    let mut q1 = Quat::from_xyzw(get(a1), get(a1 + 1), get(a1 + 2), get(a1 + 3)).normalize();
    if q0.dot(q1) < 0.0 {
        q1 = -q1;
    }
    q0.slerp(q1, alpha).normalize().to_array()
}
