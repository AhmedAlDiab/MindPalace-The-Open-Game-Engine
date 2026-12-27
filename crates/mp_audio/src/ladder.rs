//! Voice-budgeted combo pitch ladders and cooldown throttlers (zero-alloc).

use crate::synth::{Scale, SynthNote, midi_to_hz, scale_midi, semitone_ratio};
use crate::{MAX_VOICES, finite};

/// Fixed-size rate limiter preventing rapid bursts from clipping or starving voices.
#[derive(Clone, Copy, Debug, Default)]
pub struct CooldownGate {
    min_interval_s: f64,
    last_fire_s: Option<f64>,
    dropped: u64,
}

impl CooldownGate {
    /// Creates a gate requiring at least `min_interval_s` seconds between triggers.
    /// Negative or non-finite intervals are clamped to `0.0`.
    pub fn new(min_interval_s: f32) -> Self {
        Self {
            min_interval_s: f64::from(finite(min_interval_s, 0.0).max(0.0)),
            last_fire_s: None,
            dropped: 0,
        }
    }

    /// Attempts to fire at `now_s`. Returns `false` and increments `dropped_count`
    /// when `now_s` is non-finite, moves backwards, or falls inside the cooldown window.
    pub fn try_fire(&mut self, now_s: f64) -> bool {
        if !now_s.is_finite() {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        if let Some(last) = self.last_fire_s {
            let dt = now_s - last;
            if !dt.is_finite() || dt < 0.0 || dt < self.min_interval_s {
                self.dropped = self.dropped.saturating_add(1);
                return false;
            }
        }
        self.last_fire_s = Some(now_s);
        true
    }

    /// Reset state to initial defaults.
    pub fn reset(&mut self) {
        self.last_fire_s = None;
        self.dropped = 0;
    }

    /// Dropped count.
    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }
}

/// Configuration for [`ComboPitchLadder`].
#[derive(Clone, Copy, Debug)]
pub struct ComboLadderConfig {
    /// Base midi.
    pub base_midi: u8,
    /// Scale.
    pub scale: Scale,
    /// Maximum steps.
    pub max_steps: u8,
    /// Reset after s.
    pub reset_after_s: f32,
    /// Minimum interval s.
    pub min_interval_s: f32,
    /// Maximum concurrent voices.
    pub max_concurrent_voices: u8,
}

impl Default for ComboLadderConfig {
    fn default() -> Self {
        Self {
            base_midi: 60,
            scale: Scale::PentatonicMajor,
            max_steps: 7,
            reset_after_s: 1.5,
            min_interval_s: 0.04,
            max_concurrent_voices: 8,
        }
    }
}

impl ComboLadderConfig {
    /// Sanitized.
    pub fn sanitized(self) -> Self {
        Self {
            base_midi: self.base_midi.min(127),
            scale: self.scale,
            max_steps: self.max_steps,
            reset_after_s: finite(self.reset_after_s, 0.0).max(0.0),
            min_interval_s: finite(self.min_interval_s, 0.0).max(0.0),
            max_concurrent_voices: self.max_concurrent_voices.min(MAX_VOICES as u8),
        }
    }
}

/// Ascending pitch-ladder state with timeout reset, cooldown, and voice-budget gating.
#[derive(Clone, Copy, Debug)]
pub struct ComboPitchLadder {
    config: ComboLadderConfig,
    cooldown: CooldownGate,
    step: u8,
    last_trigger_s: Option<f64>,
    throttled: u64,
}

impl ComboPitchLadder {
    /// Create a new instance.
    pub fn new(config: ComboLadderConfig) -> Self {
        let config = config.sanitized();
        Self {
            cooldown: CooldownGate::new(config.min_interval_s),
            config,
            step: 0,
            last_trigger_s: None,
            throttled: 0,
        }
    }

    /// Reset state to initial defaults.
    pub fn reset(&mut self) {
        self.cooldown.reset();
        self.step = 0;
        self.last_trigger_s = None;
        self.throttled = 0;
    }

    /// Current zero-based ladder step (`0..=max_steps`).
    pub fn step(&self) -> u8 {
        self.step
    }

    /// Current semitone offset above `base_midi`.
    pub fn current_semitones(&self) -> i32 {
        let midi = scale_midi(
            self.config.base_midi,
            self.config.scale,
            i32::from(self.step),
        );
        i32::from(midi) - i32::from(self.config.base_midi)
    }

    /// Current playback pitch ratio (`2^(semitones/12)`).
    pub fn current_pitch_ratio(&self) -> f32 {
        semitone_ratio(self.current_semitones() as f32).clamp(0.25, 4.0)
    }

    /// Throttled count.
    pub fn throttled_count(&self) -> u64 {
        self.throttled
    }

    /// Attempts to trigger the next ladder step at `now_s` given `active_voices`.
    /// Returns `Some((midi_note, pitch_ratio))` when allowed by cooldown and voice budget.
    pub fn trigger(&mut self, now_s: f64, active_voices: usize) -> Option<(u8, f32)> {
        if !now_s.is_finite()
            || self.config.max_concurrent_voices == 0
            || active_voices >= usize::from(self.config.max_concurrent_voices)
        {
            self.throttled = self.throttled.saturating_add(1);
            return None;
        }
        if !self.cooldown.try_fire(now_s) {
            self.throttled = self.throttled.saturating_add(1);
            return None;
        }
        if let Some(last) = self.last_trigger_s {
            let dt = now_s - last;
            if dt.is_finite() && dt > f64::from(self.config.reset_after_s) {
                self.step = 0;
            } else {
                self.step = self.step.saturating_add(1).min(self.config.max_steps);
            }
        } else {
            self.step = 0;
        }
        self.last_trigger_s = Some(now_s);
        let midi = scale_midi(
            self.config.base_midi,
            self.config.scale,
            i32::from(self.step),
        );
        let ratio = semitone_ratio((i32::from(midi) - i32::from(self.config.base_midi)) as f32)
            .clamp(0.25, 4.0);
        Some((midi, ratio))
    }

    /// Convenience helper returning `(pitch_ratio, gain)` for clip-based combos.
    pub fn trigger_clip(
        &mut self,
        now_s: f64,
        active_voices: usize,
        base_gain: f32,
    ) -> Option<(f32, f32)> {
        let (_midi, ratio) = self.trigger(now_s, active_voices)?;
        let gain = finite(base_gain, 0.0).clamp(0.0, 1.0);
        Some((ratio, gain))
    }

    /// Convenience helper scaling a template [`SynthNote`] to the triggered ladder pitch.
    pub fn trigger_note(
        &mut self,
        now_s: f64,
        active_voices: usize,
        template: SynthNote,
    ) -> Option<SynthNote> {
        let (midi, _ratio) = self.trigger(now_s, active_voices)?;
        let mut note = template.sanitized();
        let slide_ratio = note.end_freq_hz / note.freq_hz.max(1.0);
        let freq = midi_to_hz(midi);
        note.freq_hz = freq;
        note.end_freq_hz = freq * slide_ratio;
        Some(note.sanitized())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Waveform;

    #[test]
    fn ascends_clamps_resets_and_throttles_bursts() {
        let mut ladder = ComboPitchLadder::new(ComboLadderConfig {
            base_midi: 60,
            scale: Scale::PentatonicMajor,
            max_steps: 2,
            reset_after_s: 1.0,
            min_interval_s: 0.1,
            max_concurrent_voices: 4,
        });
        let (m0, _) = ladder.trigger(0.0, 0).unwrap();
        assert_eq!(m0, 60);
        // Burst inside cooldown is throttled.
        assert!(ladder.trigger(0.05, 0).is_none());
        assert_eq!(ladder.throttled_count(), 1);
        let (m1, r1) = ladder.trigger(0.2, 1).unwrap();
        assert!(m1 > m0 && r1 > 1.0);
        let (m2, _) = ladder.trigger(0.4, 2).unwrap();
        let (m3, _) = ladder.trigger(0.6, 2).unwrap();
        assert_eq!(m2, m3, "step clamps at max_steps");
        // Voice budget reached.
        assert!(ladder.trigger(0.8, 4).is_none());
        // Timeout resets streak back to base note.
        let (mr, _) = ladder.trigger(3.0, 0).unwrap();
        assert_eq!(mr, 60);
        assert_eq!(ladder.step(), 0);
    }

    #[test]
    fn guards_non_finite_negative_and_zero_budget() {
        let mut gate = CooldownGate::new(-5.0);
        assert!(!gate.try_fire(f64::NAN));
        assert!(!gate.try_fire(f64::INFINITY));
        assert!(gate.try_fire(1.0));
        assert!(!gate.try_fire(0.5), "backwards clock rejected");
        assert_eq!(gate.dropped_count(), 3);

        let mut zero_budget = ComboPitchLadder::new(ComboLadderConfig {
            max_concurrent_voices: 0,
            ..Default::default()
        });
        let tpl = SynthNote::new(Waveform::Sine, 440.0, 0.1, 0.5);
        assert!(zero_budget.trigger_note(0.0, 0, tpl).is_none());
        assert_eq!(zero_budget.throttled_count(), 1);
    }
}
