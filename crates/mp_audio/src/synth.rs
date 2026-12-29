//! Lock-free procedural synthesis voices and startup clip baking.

pub use crate::synth_builders::{AdsrEnvelope, noise_burst, tone_sweep};
pub use crate::synth_math::{
    Chord, Scale, chord_midi, midi_to_hz, mix_seed, next_noise_sample, scale_midi, semitone_ratio,
    sin_rad_portable,
};
use crate::{CHANNELS, Clip, DEFAULT_SAMPLE_RATE, MAX_CLIP_FRAMES, finite};

/// Minimum and maximum audible oscillator frequencies (Hz).
pub const MIN_SYNTH_FREQ_HZ: f32 = 20.0;
/// Maximum synth freq Hz constant.
pub const MAX_SYNTH_FREQ_HZ: f32 = 20_000.0;
/// Maximum ADSR segment duration (seconds).
pub const MAX_ADSR_SECS: f32 = 10.0;
/// Minimum and maximum synth note duration (seconds).
pub const MIN_NOTE_SECS: f32 = 0.001;
/// Maximum note seconds constant.
pub const MAX_NOTE_SECS: f32 = 30.0;

/// Basic oscillator waveforms supported by the inline mixer synth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waveform {
    #[default]
    /// Sine variant.
    Sine,
    /// Square variant.
    Square,
    /// Triangle variant.
    Triangle,
    /// Saw variant.
    Saw,
    /// Noise variant.
    Noise,
}

/// Linear Attack-Decay-Sustain-Release amplitude envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adsr {
    /// Attack s.
    pub attack_s: f32,
    /// Decay s.
    pub decay_s: f32,
    /// Sustain.
    pub sustain: f32,
    /// Release s.
    pub release_s: f32,
}

impl Default for Adsr {
    fn default() -> Self {
        Self {
            attack_s: 0.005,
            decay_s: 0.05,
            sustain: 0.6,
            release_s: 0.05,
        }
    }
}

impl Adsr {
    /// Returns a finite, clamped copy safe for real-time synthesis.
    pub fn sanitized(self) -> Self {
        Self {
            attack_s: finite(self.attack_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
            decay_s: finite(self.decay_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
            sustain: finite(self.sustain, 0.0).clamp(0.0, 1.0),
            release_s: finite(self.release_s, 0.0).clamp(0.0, MAX_ADSR_SECS),
        }
    }
}

/// Fixed-size, `Copy` description of a single synthesized note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthNote {
    /// Waveform.
    pub waveform: Waveform,
    /// Freq Hz.
    pub freq_hz: f32,
    /// End freq Hz.
    pub end_freq_hz: f32,
    /// Duration s.
    pub duration_s: f32,
    /// Gain.
    pub gain: f32,
    /// Adsr.
    pub adsr: Adsr,
    /// Seed.
    pub seed: u64,
}

impl SynthNote {
    /// Create a new instance.
    pub fn new(waveform: Waveform, freq_hz: f32, duration_s: f32, gain: f32) -> Self {
        Self {
            waveform,
            freq_hz,
            end_freq_hz: freq_hz,
            duration_s,
            gain,
            adsr: Adsr::default(),
            seed: 0x1234_5678_9ABC_DEF0,
        }
    }

    /// Return a copy configured with slide.
    pub fn with_slide(mut self, end_freq_hz: f32) -> Self {
        self.end_freq_hz = end_freq_hz;
        self
    }

    /// Return a copy configured with adsr.
    pub fn with_adsr(mut self, adsr: Adsr) -> Self {
        self.adsr = adsr;
        self
    }

    /// Return a copy configured with seed.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Sanitizes all fields against `NaN`/`Inf`, negatives, and out-of-range bounds.
    pub fn sanitized(self) -> Self {
        let freq_hz = finite(self.freq_hz, 440.0).clamp(MIN_SYNTH_FREQ_HZ, MAX_SYNTH_FREQ_HZ);
        let end_freq_hz =
            finite(self.end_freq_hz, freq_hz).clamp(MIN_SYNTH_FREQ_HZ, MAX_SYNTH_FREQ_HZ);
        Self {
            waveform: self.waveform,
            freq_hz,
            end_freq_hz,
            duration_s: finite(self.duration_s, 0.1).clamp(MIN_NOTE_SECS, MAX_NOTE_SECS),
            gain: finite(self.gain, 0.0).clamp(0.0, 1.0),
            adsr: self.adsr.sanitized(),
            seed: self.seed,
        }
    }
}

/// Inline, allocation-free oscillator + ADSR voice state.
#[derive(Clone, Copy, Debug)]
pub struct SynthVoiceState {
    waveform: Waveform,
    phase: f64,
    start_freq: f32,
    end_freq: f32,
    gain: f32,
    sample_rate: u32,
    elapsed: u64,
    total_frames: u64,
    attack_frames: u64,
    decay_frames: u64,
    release_frames: u64,
    sustain: f32,
    rng: u64,
    active: bool,
}

impl Default for SynthVoiceState {
    fn default() -> Self {
        Self {
            waveform: Waveform::Sine,
            phase: 0.0,
            start_freq: 440.0,
            end_freq: 440.0,
            gain: 0.0,
            sample_rate: DEFAULT_SAMPLE_RATE,
            elapsed: 0,
            total_frames: 0,
            attack_frames: 0,
            decay_frames: 0,
            release_frames: 0,
            sustain: 0.0,
            rng: 1,
            active: false,
        }
    }
}

impl SynthVoiceState {
    /// Start.
    pub fn start(&mut self, note: SynthNote, sample_rate: u32) {
        let n = note.sanitized();
        let sr = sample_rate.max(1);
        let total = ((f64::from(n.duration_s) * f64::from(sr)).round() as u64)
            .clamp(1, MAX_CLIP_FRAMES as u64);
        let attack = (f64::from(n.adsr.attack_s) * f64::from(sr)).round() as u64;
        let decay = (f64::from(n.adsr.decay_s) * f64::from(sr)).round() as u64;
        let release = ((f64::from(n.adsr.release_s) * f64::from(sr)).round() as u64).min(total);
        *self = Self {
            waveform: n.waveform,
            phase: 0.0,
            start_freq: n.freq_hz,
            end_freq: n.end_freq_hz,
            gain: n.gain,
            sample_rate: sr,
            elapsed: 0,
            total_frames: total,
            attack_frames: attack,
            decay_frames: decay,
            release_frames: release,
            sustain: n.adsr.sustain,
            rng: n.seed,
            active: n.gain > 0.0,
        };
    }

    /// Set sample rate.
    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let new_sr = sample_rate.max(1);
        if new_sr == self.sample_rate {
            return;
        }
        let ratio = f64::from(new_sr) / f64::from(self.sample_rate.max(1));
        self.elapsed = ((self.elapsed as f64) * ratio).round() as u64;
        self.total_frames = (((self.total_frames as f64) * ratio).round() as u64).max(1);
        self.attack_frames = ((self.attack_frames as f64) * ratio).round() as u64;
        self.decay_frames = ((self.decay_frames as f64) * ratio).round() as u64;
        self.release_frames = ((self.release_frames as f64) * ratio).round() as u64;
        self.sample_rate = new_sr;
    }

    /// Return `true` if active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Progress.
    pub fn progress(&self) -> f64 {
        if self.total_frames == 0 {
            1.0
        } else {
            (self.elapsed as f64 / self.total_frames as f64).clamp(0.0, 1.0)
        }
    }

    /// Next sample.
    pub fn next_sample(&mut self) -> f32 {
        if !self.active || self.elapsed >= self.total_frames {
            self.active = false;
            return 0.0;
        }
        let t = self.elapsed as f32 / self.total_frames.max(1) as f32;
        let freq = self.start_freq + (self.end_freq - self.start_freq) * t;
        let env = self.envelope();
        let raw = match self.waveform {
            Waveform::Sine => sin_rad_portable(self.phase * core::f64::consts::TAU),
            Waveform::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Waveform::Triangle => {
                let p = self.phase as f32;
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            Waveform::Saw => (self.phase as f32 * 2.0 - 1.0).clamp(-1.0, 1.0),
            Waveform::Noise => next_noise_sample(&mut self.rng),
        };
        self.phase = (self.phase + f64::from(freq) / f64::from(self.sample_rate.max(1))).fract();
        self.elapsed += 1;
        if self.elapsed >= self.total_frames {
            self.active = false;
        }
        finite(raw * env * self.gain, 0.0).clamp(-1.0, 1.0)
    }

    fn ads_level(&self, frame: u64) -> f32 {
        if self.attack_frames > 0 && frame < self.attack_frames {
            return (frame as f32 / self.attack_frames as f32).clamp(0.0, 1.0);
        }
        let after_attack = frame.saturating_sub(self.attack_frames);
        if self.decay_frames > 0 && after_attack < self.decay_frames {
            let d = after_attack as f32 / self.decay_frames as f32;
            return 1.0 + (self.sustain - 1.0) * d.clamp(0.0, 1.0);
        }
        self.sustain
    }

    fn envelope(&self) -> f32 {
        let i = self.elapsed;
        let sustain_end = self.total_frames.saturating_sub(self.release_frames);
        if self.release_frames == 0 || i < sustain_end {
            return self.ads_level(i);
        }
        if sustain_end == 0 {
            // Very short note (release >= duration): keep a smooth attack ramp
            // followed by a linear release down to 0 so sample 0 never clicks.
            let eff_attack = self.attack_frames.min(self.total_frames / 2);
            if i < eff_attack {
                return (i as f32 / eff_attack as f32).clamp(0.0, 1.0);
            }
            let rel_len = self.total_frames.saturating_sub(eff_attack).max(1);
            let peak = if eff_attack > 0 { 1.0 } else { self.sustain };
            let rem = self.total_frames.saturating_sub(i) as f32 / rel_len as f32;
            return peak * rem.clamp(0.0, 1.0);
        }
        let start_level = self.ads_level(sustain_end);
        let rem = self.total_frames.saturating_sub(i) as f32 / self.release_frames as f32;
        start_level * rem.clamp(0.0, 1.0)
    }
}

/// Renders `note` into a 48 kHz interleaved-stereo [`Clip`], capped at [`MAX_CLIP_FRAMES`].
pub fn bake_synth_clip(note: SynthNote) -> Clip {
    let mut voice = SynthVoiceState::default();
    voice.start(note, DEFAULT_SAMPLE_RATE);
    let frames = (voice.total_frames as usize).clamp(1, MAX_CLIP_FRAMES);
    let mut samples = Vec::with_capacity(frames * CHANNELS);
    for _ in 0..frames {
        let s = voice.next_sample();
        samples.push(s);
        samples.push(s);
    }
    Clip::from_boxed(samples.into_boxed_slice()).expect("bounded stereo clip")
}
