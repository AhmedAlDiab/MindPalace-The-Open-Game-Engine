//! High-level deterministic 48 kHz stereo procedural SFX builders.

use crate::synth::{Adsr, MAX_ADSR_SECS, SynthNote, Waveform, bake_synth_clip};
use crate::{Clip, DEFAULT_SAMPLE_RATE, finite};

/// Attack-Decay-Sustain-Release envelope descriptor for procedural SFX builders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrEnvelope {
    /// Attack time in seconds.
    pub attack_s: f32,
    /// Decay time in seconds.
    pub decay_s: f32,
    /// Sustain level in `0.0..=1.0`.
    pub sustain: f32,
    /// Release time in seconds.
    pub release_s: f32,
}

impl Default for AdsrEnvelope {
    fn default() -> Self {
        Self::from_adsr(Adsr::default())
    }
}

impl AdsrEnvelope {
    /// Creates a new envelope, sanitizing non-finite or out-of-range parameters.
    pub fn new(attack_s: f32, decay_s: f32, sustain: f32, release_s: f32) -> Self {
        Self {
            attack_s: finite(attack_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
            decay_s: finite(decay_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
            sustain: finite(sustain, 0.0).clamp(0.0, 1.0),
            release_s: finite(release_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
        }
    }

    /// Converts from the mixer's [`Adsr`] representation.
    pub fn from_adsr(adsr: Adsr) -> Self {
        Self::new(adsr.attack_s, adsr.decay_s, adsr.sustain, adsr.release_s)
    }

    /// Converts to the mixer's [`Adsr`] representation.
    pub fn to_adsr(self) -> Adsr {
        Adsr {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
        }
        .sanitized()
    }

    /// Deterministically evaluates the envelope gain at `elapsed_frames` of `total_frames`.
    pub fn gain_at(self, elapsed_frames: u64, total_frames: u64, sample_rate: u32) -> f32 {
        if total_frames == 0 || elapsed_frames >= total_frames {
            return 0.0;
        }
        let env = self.to_adsr();
        let sr = f64::from(sample_rate.max(1));
        let attack = (f64::from(env.attack_s) * sr).round() as u64;
        let decay = (f64::from(env.decay_s) * sr).round() as u64;
        let release = ((f64::from(env.release_s) * sr).round() as u64).min(total_frames);
        let sustain_end = total_frames.saturating_sub(release);
        let ads = |frame: u64| -> f32 {
            if attack > 0 && frame < attack {
                return (frame as f32 / attack as f32).clamp(0.0, 1.0);
            }
            let after_attack = frame.saturating_sub(attack);
            if decay > 0 && after_attack < decay {
                let d = after_attack as f32 / decay as f32;
                return 1.0 + (env.sustain - 1.0) * d.clamp(0.0, 1.0);
            }
            env.sustain
        };
        if release == 0 || elapsed_frames < sustain_end {
            return ads(elapsed_frames);
        }
        if sustain_end == 0 {
            let eff_attack = attack.min(total_frames / 2);
            if elapsed_frames < eff_attack {
                return (elapsed_frames as f32 / eff_attack as f32).clamp(0.0, 1.0);
            }
            let rel_len = total_frames.saturating_sub(eff_attack).max(1);
            let peak = if eff_attack > 0 { 1.0 } else { env.sustain };
            let rem = total_frames.saturating_sub(elapsed_frames) as f32 / rel_len as f32;
            return peak * rem.clamp(0.0, 1.0);
        }
        let start_level = ads(sustain_end);
        let rem = total_frames.saturating_sub(elapsed_frames) as f32 / release as f32;
        start_level * rem.clamp(0.0, 1.0)
    }

    /// Evaluates the envelope at `elapsed_frames` for [`DEFAULT_SAMPLE_RATE`] (48 kHz).
    pub fn gain_at_48k(self, elapsed_frames: u64, total_frames: u64) -> f32 {
        self.gain_at(elapsed_frames, total_frames, DEFAULT_SAMPLE_RATE)
    }
}

/// Synthesizes a deterministic 48 kHz interleaved stereo frequency-sweep clip.
pub fn tone_sweep(
    start_hz: f32,
    end_hz: f32,
    duration_sec: f32,
    waveform: Waveform,
    envelope: AdsrEnvelope,
    gain: f32,
) -> Clip {
    bake_synth_clip(
        SynthNote::new(waveform, start_hz, duration_sec, gain)
            .with_slide(end_hz)
            .with_adsr(envelope.to_adsr()),
    )
}

/// Synthesizes a deterministic 48 kHz interleaved stereo noise burst using `seed`.
pub fn noise_burst(seed: u64, duration_sec: f32, envelope: AdsrEnvelope, gain: f32) -> Clip {
    bake_synth_clip(
        SynthNote::new(Waveform::Noise, 440.0, duration_sec, gain)
            .with_adsr(envelope.to_adsr())
            .with_seed(seed),
    )
}
