//! Small, deterministic stereo mixer.
//!
//! M0 does not ship audio, but the release profile gives this crate
//! `opt-level = 3` because sample-rate conversion and mixing are hot loops.
//! Keeping a real mixer here now means the profile override has something to
//! optimise and the backend crates (AAudio on Android, `cpal` on desktop) only
//! need to feed buffers.
//!
//! The mixer is intentionally dependency-free and works on `no_std`-style
//! slices so the same code runs behind AAudio's callback.

pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// One stereo sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StereoFrame {
    pub left: f32,
    pub right: f32,
}

impl StereoFrame {
    pub const SILENCE: Self = Self {
        left: 0.0,
        right: 0.0,
    };

    pub const fn new(left: f32, right: f32) -> Self {
        Self { left, right }
    }

    pub fn clamped(self) -> Self {
        Self {
            left: self.left.clamp(-1.0, 1.0),
            right: self.right.clamp(-1.0, 1.0),
        }
    }
}

/// A single sine oscillator voice. Enough to prove buffer plumbing; the real
/// mixer will add decoded streams and spatialisation.
#[derive(Clone, Debug)]
struct Voice {
    phase: f32,
    phase_step: f32,
    gain: f32,
    remaining: u64,
}

impl Voice {
    fn next(&mut self) -> StereoFrame {
        if self.remaining == 0 {
            return StereoFrame::SILENCE;
        }
        let sample = (self.phase * core::f32::consts::TAU).sin() * self.gain;
        self.phase += self.phase_step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        self.remaining -= 1;
        // Constant-power pan deliberately fixed to centre for now.
        StereoFrame::new(sample, sample)
    }
}

/// Sums voices into an output buffer.
#[derive(Clone, Debug)]
pub struct Mixer {
    master_gain: f32,
    sample_rate: u32,
    voices: Vec<Voice>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(DEFAULT_SAMPLE_RATE)
    }
}

impl Mixer {
    pub fn new(sample_rate: u32) -> Self {
        assert!(sample_rate > 0, "sample rate must be positive");
        Self {
            master_gain: 0.8,
            sample_rate,
            voices: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        assert!(sample_rate > 0, "sample rate must be positive");
        // Recompute every voice's phase step so tones stay in tune after a
        // device change (AAudio reports the real rate at start).
        for voice in &mut self.voices {
            // Recover the frequency from the old step.
            let frequency = voice.phase_step * self.sample_rate as f32;
            voice.phase_step = frequency / sample_rate as f32;
        }
        self.sample_rate = sample_rate;
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        self.master_gain = gain.clamp(0.0, 1.0);
    }

    pub fn master_gain(&self) -> f32 {
        self.master_gain
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.remaining > 0).count()
    }

    /// Queue a sine tone. `duration_seconds` is clamped to a sane range so a
    /// malformed scene cannot allocate for minutes.
    pub fn play_tone(&mut self, frequency_hz: f32, gain: f32, duration_seconds: f32) {
        let frequency = frequency_hz.clamp(20.0, self.sample_rate as f32 * 0.45);
        let duration = duration_seconds.clamp(0.0, 10.0);
        let frames = (duration * self.sample_rate as f32) as u64;
        if frames == 0 {
            return;
        }
        self.voices.push(Voice {
            phase: 0.0,
            phase_step: frequency / self.sample_rate as f32,
            gain: gain.clamp(0.0, 1.0),
            remaining: frames,
        });
    }

    /// Render `out.len()` frames, mixing all active voices. The buffer is
    /// overwritten, not accumulated, so callers can reuse it every callback.
    pub fn mix(&mut self, out: &mut [StereoFrame]) {
        for frame in out.iter_mut() {
            let mut left = 0.0;
            let mut right = 0.0;
            for voice in &mut self.voices {
                let sample = voice.next();
                left += sample.left;
                right += sample.right;
            }
            *frame = StereoFrame::new(left * self.master_gain, right * self.master_gain).clamped();
        }
        self.voices.retain(|voice| voice.remaining > 0);
    }

    /// Render interleaved `f32` samples (AAudio / cpal native layout).
    pub fn mix_interleaved(&mut self, out: &mut [f32]) {
        debug_assert_eq!(out.len() % CHANNELS, 0);
        for chunk in out.chunks_exact_mut(CHANNELS) {
            let mut left = 0.0;
            let mut right = 0.0;
            for voice in &mut self.voices {
                let sample = voice.next();
                left += sample.left;
                right += sample.right;
            }
            chunk[0] = (left * self.master_gain).clamp(-1.0, 1.0);
            chunk[1] = (right * self.master_gain).clamp(-1.0, 1.0);
        }
        self.voices.retain(|voice| voice.remaining > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_when_no_voices() {
        let mut mixer = Mixer::new(48_000);
        let mut buf = [StereoFrame::new(1.0, 1.0); 64];
        mixer.mix(&mut buf);
        assert!(buf.iter().all(|frame| *frame == StereoFrame::SILENCE));
    }

    #[test]
    fn tone_finishes_after_duration() {
        let mut mixer = Mixer::new(48_000);
        mixer.play_tone(440.0, 1.0, 0.001);
        let mut buf = vec![StereoFrame::SILENCE; 96];
        mixer.mix(&mut buf);
        assert_eq!(mixer.active_voices(), 0);
    }

    #[test]
    fn output_is_clamped() {
        let mut mixer = Mixer::new(48_000);
        mixer.set_master_gain(1.0);
        for _ in 0..8 {
            mixer.play_tone(440.0, 1.0, 0.01);
        }
        let mut buf = vec![StereoFrame::SILENCE; 128];
        mixer.mix(&mut buf);
        assert!(
            buf.iter()
                .all(|f| f.left.abs() <= 1.0 && f.right.abs() <= 1.0)
        );
    }

    #[test]
    fn sample_rate_change_keeps_phase_step_meaningful() {
        let mut mixer = Mixer::new(48_000);
        mixer.play_tone(1_000.0, 0.5, 1.0);
        mixer.set_sample_rate(44_100);
        assert_eq!(mixer.sample_rate(), 44_100);
        assert_eq!(mixer.active_voices(), 1);
    }
}
