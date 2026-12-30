//! Zero-allocation deterministic 2D and 3D spatial audio attenuation and stereo panning.

/// Distance attenuation curve used by [`compute_spatial_2d`] and [`compute_spatial_3d`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttenuationModel {
    /// Linear rolloff from `1.0` at `min_distance` to `0.0` at `max_distance`.
    #[default]
    Linear,
    /// Inverse distance curve `min / (min + rolloff * (d - min))`.
    Inverse,
    /// Exponential curve `(d / min).powf(-rolloff)`.
    Exponential,
}

/// Parameters controlling distance attenuation and stereo pan spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialAudioConfig {
    /// Attenuation falloff curve.
    pub model: AttenuationModel,
    /// Distance within which gain stays at full `base_gain`.
    pub min_distance: f32,
    /// Distance beyond which linear attenuation reaches zero (and distance is clamped).
    pub max_distance: f32,
    /// Falloff steepness multiplier (`>= 0.0`).
    pub rolloff: f32,
    /// Lateral distance producing full left (`-1.0`) or right (`+1.0`) stereo pan.
    pub max_pan_distance: f32,
}

impl Default for SpatialAudioConfig {
    fn default() -> Self {
        Self {
            model: AttenuationModel::Linear,
            min_distance: 1.0,
            max_distance: 20.0,
            rolloff: 1.0,
            max_pan_distance: 10.0,
        }
    }
}

/// Computed mono attenuation, stereo pan, and equal-power left/right channel gains.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpatialMix {
    /// Attenuated mono gain in `0.0..=1.0`.
    pub gain: f32,
    /// Stereo pan position in `-1.0` (hard left) .. `1.0` (hard right).
    pub pan: f32,
    /// Equal-power left channel gain in `0.0..=1.0`.
    pub left_gain: f32,
    /// Equal-power right channel gain in `0.0..=1.0`.
    pub right_gain: f32,
}

/// Compute attenuation and equal-power stereo pan in 2D (`0` heap allocations).
pub fn compute_spatial_2d(
    listener: [f32; 2],
    source: [f32; 2],
    base_gain: f32,
    cfg: &SpatialAudioConfig,
) -> SpatialMix {
    if !listener[0].is_finite()
        || !listener[1].is_finite()
        || !source[0].is_finite()
        || !source[1].is_finite()
    {
        return SpatialMix::default();
    }
    let dx = source[0] - listener[0];
    let dy = source[1] - listener[1];
    let dist = (dx * dx + dy * dy).sqrt();
    compute_mix(dist, dx, base_gain, cfg)
}

/// Compute attenuation and equal-power stereo pan in 3D (`0` heap allocations).
pub fn compute_spatial_3d(
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
    source_pos: [f32; 3],
    base_gain: f32,
    cfg: &SpatialAudioConfig,
) -> SpatialMix {
    if !listener_pos.iter().all(|v| v.is_finite())
        || !listener_right.iter().all(|v| v.is_finite())
        || !source_pos.iter().all(|v| v.is_finite())
    {
        return SpatialMix::default();
    }
    let dx = source_pos[0] - listener_pos[0];
    let dy = source_pos[1] - listener_pos[1];
    let dz = source_pos[2] - listener_pos[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let lateral = dx * listener_right[0] + dy * listener_right[1] + dz * listener_right[2];
    compute_mix(dist, lateral, base_gain, cfg)
}

fn compute_mix(dist: f32, lateral: f32, base_gain: f32, cfg: &SpatialAudioConfig) -> SpatialMix {
    let base = crate::finite(base_gain, 0.0).clamp(0.0, 1.0);
    if !dist.is_finite() || !lateral.is_finite() || base == 0.0 {
        return SpatialMix::default();
    }
    let min_d = crate::finite(cfg.min_distance, 0.0).max(0.0001);
    let max_d = crate::finite(cfg.max_distance, min_d + 1.0).max(min_d + 0.0001);
    let rolloff = crate::finite(cfg.rolloff, 1.0).max(0.0);
    let max_pan = crate::finite(cfg.max_pan_distance, 1.0).max(0.0001);

    let clamped_d = dist.clamp(min_d, max_d);
    let atten = match cfg.model {
        AttenuationModel::Linear => {
            if dist >= max_d {
                0.0
            } else {
                (1.0 - rolloff * (clamped_d - min_d) / (max_d - min_d)).clamp(0.0, 1.0)
            }
        }
        AttenuationModel::Inverse => {
            let denom = min_d + rolloff * (clamped_d - min_d);
            if denom > 0.0 && denom.is_finite() {
                (min_d / denom).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
        AttenuationModel::Exponential => {
            let ratio = (clamped_d / min_d).max(1.0);
            let value = ratio.powf(-rolloff);
            crate::finite(value, 0.0).clamp(0.0, 1.0)
        }
    };
    let gain = crate::finite(base * atten, 0.0).clamp(0.0, 1.0);
    let pan = crate::finite(lateral / max_pan, 0.0).clamp(-1.0, 1.0);
    let left_gain = crate::finite(gain * ((1.0 - pan) * 0.5).sqrt(), 0.0).clamp(0.0, 1.0);
    let right_gain = crate::finite(gain * ((1.0 + pan) * 0.5).sqrt(), 0.0).clamp(0.0, 1.0);
    SpatialMix {
        gain,
        pan,
        left_gain,
        right_gain,
    }
}

#[cfg(test)]
#[path = "spatial_tests.rs"]
mod tests;
