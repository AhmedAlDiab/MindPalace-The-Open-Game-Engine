//! Allocation-free, fixed-capacity stereo clip mixing.

use crate::synth::{SynthNote, SynthVoiceState};
use crate::{CHANNELS, ClipBank, ClipId, DEFAULT_SAMPLE_RATE, StereoFrame};
use std::sync::Arc;

/// The maximum number of simultaneously sounding clips.
pub const MAX_VOICES: usize = 32;
/// The duration of gain transitions used to avoid discontinuities.
pub const GAIN_RAMP_FRAMES: usize = 64;

/// Mix bus. `Sfx` for effects/UI, `Music` for looping beds; each bus has its
/// own ramped gain and mute so music can duck under a sting without
/// touching effect levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioBus {
    #[default]
    /// Sound effect variant.
    Sfx,
    /// Music variant.
    Music,
}

impl AudioBus {
    /// Index.
    pub const fn index(self) -> usize {
        match self {
            AudioBus::Sfx => 0,
            AudioBus::Music => 1,
        }
    }
}

#[inline]
fn bounded_sample(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug)]
enum VoiceSource {
    Clip {
        clip: ClipId,
        position: f64,
        step: f64,
        looping: bool,
    },
    Synth(SynthVoiceState),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Voice {
    source: VoiceSource,
    gain: GainRamp,
    pub(crate) active: bool,
    bus: AudioBus,
    pitch: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            source: VoiceSource::Clip {
                clip: ClipId(0),
                position: 0.0,
                step: 1.0,
                looping: false,
            },
            gain: GainRamp::new(0.),
            active: false,
            bus: AudioBus::Sfx,
            pitch: 1.0,
        }
    }
}

impl Voice {
    /// Steal priority: non-looping first, then the largest fraction played (the
    /// voice closest to finishing, so the audible cut is shortest).
    pub(crate) fn steal_key(&self, bank: &ClipBank) -> (bool, f64) {
        match self.source {
            VoiceSource::Clip {
                clip,
                position,
                looping,
                ..
            } => {
                let frames = bank.get(clip).map_or(0, |c| c.frames());
                (looping, -(position / frames.max(1) as f64))
            }
            VoiceSource::Synth(synth) => (false, -synth.progress()),
        }
    }

    pub(crate) fn start(
        &mut self,
        clip: ClipId,
        output_rate: u32,
        gain: f32,
        looping: bool,
        bus: AudioBus,
        pitch: f32,
    ) {
        let pitch = crate::finite(pitch, 1.).clamp(0.25, 4.0);
        let step = f64::from(DEFAULT_SAMPLE_RATE) / f64::from(output_rate) * f64::from(pitch);
        self.source = VoiceSource::Clip {
            clip,
            position: 0.0,
            step,
            looping,
        };
        self.pitch = pitch;
        self.gain = GainRamp::new(0.);
        self.gain.set(gain);
        self.active = true;
        self.bus = bus;
    }

    pub(crate) fn start_note(&mut self, note: SynthNote, output_rate: u32, bus: AudioBus) {
        let mut synth = SynthVoiceState::default();
        synth.start(note, output_rate);
        self.source = VoiceSource::Synth(synth);
        self.pitch = 1.0;
        self.gain = GainRamp::new(0.);
        self.gain.set(1.0);
        self.active = synth.is_active();
        self.bus = bus;
    }

    fn set_gain(&mut self, gain: f32) {
        self.gain.set(gain);
        if self.gain.current == 0. && self.gain.target == 0. {
            // A voice stopped before its attack produced sound is already
            // silent and needs no artificial 64-frame lifetime.
            self.active = false;
        }
    }

    fn next(&mut self, bank: &ClipBank) -> StereoFrame {
        if !self.active {
            return StereoFrame::SILENCE;
        }
        let (left, right) = match &mut self.source {
            VoiceSource::Clip {
                clip,
                position,
                step,
                looping,
            } => {
                let Some(clip) = bank.get(*clip) else {
                    self.active = false;
                    return StereoFrame::SILENCE;
                };
                let samples = clip.samples();
                let frames = clip.frames();
                let index = *position as usize;
                if index >= frames {
                    self.active = false;
                    return StereoFrame::SILENCE;
                }
                let fraction = (*position - index as f64) as f32;
                let next = if *looping {
                    (index + 1) % frames
                } else {
                    (index + 1).min(frames - 1)
                };
                let offset = index * CHANNELS;
                let next_offset = next * CHANNELS;
                let l0 = bounded_sample(samples[offset]);
                let l1 = bounded_sample(samples[next_offset]);
                let r0 = bounded_sample(samples[offset + 1]);
                let r1 = bounded_sample(samples[next_offset + 1]);
                let l = l0 + (l1 - l0) * fraction;
                let r = r0 + (r1 - r0) * fraction;
                *position += *step;
                if *position >= frames as f64 {
                    if *looping {
                        *position %= frames as f64;
                    } else {
                        self.active = false;
                    }
                }
                (l, r)
            }
            VoiceSource::Synth(synth) => {
                let s = bounded_sample(synth.next_sample());
                if !synth.is_active() {
                    self.active = false;
                }
                (s, s)
            }
        };

        let gain = self.gain.next();
        if self.gain.remaining == 0 && self.gain.target == 0. {
            self.active = false;
        }
        StereoFrame::new(left * gain, right * gain)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining: usize,
}

impl GainRamp {
    fn new(gain: f32) -> Self {
        let gain = crate::finite(gain, 0.).clamp(0., 1.);
        Self {
            current: gain,
            target: gain,
            step: 0.0,
            remaining: 0,
        }
    }

    pub(crate) fn set(&mut self, gain: f32) {
        self.current = crate::finite(self.current, 0.);
        self.remaining = GAIN_RAMP_FRAMES;
        self.target = crate::finite(gain, 0.).clamp(0.0, 1.0);
        self.step = (self.target - self.current) / GAIN_RAMP_FRAMES as f32;
    }

    fn next(&mut self) -> f32 {
        self.target = crate::finite(self.target, 0.);
        self.current = crate::finite(self.current, self.target);
        self.step = crate::finite(self.step, 0.);
        let value = self.current;
        self.remaining = self.remaining.saturating_sub(1);
        self.current += self.step;
        if self.remaining == 0
            || self.step == 0.
            || (self.step >= 0.0 && self.current >= self.target)
            || (self.step < 0.0 && self.current <= self.target)
        {
            self.remaining = 0;
            self.current = self.target;
            self.step = 0.0;
        }
        value
    }
}

/// A fixed 32-voice mixer over an immutable [`ClipBank`].
///
/// All source clips are 48 kHz interleaved stereo. Playback uses linear
/// interpolation to the output rate. No method that starts or renders playback
/// allocates, locks, or grows storage.
/// Fall back to [`DEFAULT_SAMPLE_RATE`] when a device reports `0` Hz.
fn sanitize_sample_rate(sample_rate: u32) -> u32 {
    if sample_rate == 0 {
        log::error!("[audio] device reported a 0 Hz sample rate; using {DEFAULT_SAMPLE_RATE}");
        DEFAULT_SAMPLE_RATE
    } else {
        sample_rate
    }
}

/// Mixer.
pub struct Mixer {
    pub(crate) voices: [Voice; MAX_VOICES],
    pub(crate) bank: Arc<ClipBank>,
    pub(crate) sample_rate: u32,
    master: GainRamp,
    pub(crate) bus_ramps: [GainRamp; 2],
    pub(crate) bus_gain: [f32; 2],
    pub(crate) bus_muted: [bool; 2],
}

impl Mixer {
    /// Creates a mixer at the device's actual output sample rate.
    ///
    /// A device that reports `0` Hz is a driver bug, not a programming error:
    /// the mixer falls back to [`DEFAULT_SAMPLE_RATE`] instead of aborting the
    /// audio thread on Android.
    pub fn new(sample_rate: u32, bank: Arc<ClipBank>) -> Self {
        let sample_rate = sanitize_sample_rate(sample_rate);
        Self {
            voices: [Voice::default(); MAX_VOICES],
            bank,
            sample_rate,
            master: GainRamp::new(0.8),
            bus_ramps: [GainRamp::new(1.0); 2],
            bus_gain: [1.0; 2],
            bus_muted: [false; 2],
        }
    }

    /// Returns the output sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Changes the output rate and updates resampling steps for active voices.
    ///
    /// Clip assets are normalized to [`DEFAULT_SAMPLE_RATE`] (48 kHz) at load
    /// time, so each active clip voice rescales its phase step relative to that
    /// canonical rate while synth voices update their oscillator increment.
    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sample_rate = sanitize_sample_rate(sample_rate);
        self.sample_rate = sample_rate;
        let base = f64::from(DEFAULT_SAMPLE_RATE) / f64::from(sample_rate);
        for voice in &mut self.voices {
            match &mut voice.source {
                VoiceSource::Clip { step, .. } => *step = base * f64::from(voice.pitch),
                VoiceSource::Synth(synth) => synth.set_sample_rate(sample_rate),
            }
        }
    }

    /// Returns the shared clip bank.
    pub fn clip_bank(&self) -> &Arc<ClipBank> {
        &self.bank
    }

    /// Starts a click-free gain transition to `gain`, clamped to `0.0..=1.0`.
    pub fn set_master_gain(&mut self, gain: f32) {
        self.master.set(gain);
    }

    /// Returns the target master gain, not the instantaneous ramp value.
    pub fn master_gain(&self) -> f32 {
        self.master.target
    }

    /// Returns the number of active voices, including voices fading out.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|voice| voice.active).count()
    }

    /// Test-only snapshot of one voice: `(clip, position, looping, active)`.
    #[cfg(test)]
    pub(crate) fn voice_state(&self, index: usize) -> Option<(ClipId, f64, bool, bool)> {
        self.voices.get(index).map(|voice| match voice.source {
            VoiceSource::Clip {
                clip,
                position,
                looping,
                ..
            } => (clip, position, looping, voice.active),
            VoiceSource::Synth(s) => (ClipId(u32::MAX), s.progress(), false, voice.active),
        })
    }

    /// Starts a procedural synth note on `bus`, allocating no heap memory.
    pub fn play_note(&mut self, note: SynthNote, bus: AudioBus) {
        let slot = self
            .voices
            .iter()
            .position(|voice| !voice.active)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        a.steal_key(&self.bank)
                            .partial_cmp(&b.steal_key(&self.bank))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map_or(0, |(index, _)| index)
            });
        self.voices[slot].start_note(note, self.sample_rate, bus);
    }

    /// Starts a clip, using a free voice or replacing the first active slot.
    ///
    /// The initial gain is zero and ramps up over [`GAIN_RAMP_FRAMES`]. An empty
    /// or out-of-range clip is ignored. `looping` controls end-of-clip wrapping.
    pub fn play(&mut self, clip: ClipId, gain: f32, looping: bool) {
        self.play_on_bus(clip, AudioBus::Sfx, gain, 1.0, looping);
    }

    /// Ramps every occurrence of a clip to a new gain.
    pub fn set_clip_gain(&mut self, clip: ClipId, gain: f32) {
        for voice in &mut self.voices {
            if voice.active
                && matches!(voice.source, VoiceSource::Clip { clip: c, .. } if c == clip)
            {
                voice.set_gain(gain);
            }
        }
    }

    /// Click-free stop for every occurrence of a clip.
    pub fn stop_clip(&mut self, clip: ClipId) {
        self.set_clip_gain(clip, 0.0);
    }

    /// Click-free stop for all voices.
    pub fn stop_all(&mut self) {
        for voice in &mut self.voices {
            if voice.active {
                voice.set_gain(0.0);
            }
        }
    }

    /// Produces one frame without allocating.
    pub fn next_frame(&mut self) -> StereoFrame {
        self.mix_frame(StereoFrame::SILENCE)
    }
    pub(crate) fn mix_frame(&mut self, music: StereoFrame) -> StereoFrame {
        self.mix_frame_unclamped(music).clamped()
    }

    pub(crate) fn mix_frame_unclamped(&mut self, music: StereoFrame) -> StereoFrame {
        let bus_gains = [self.bus_ramps[0].next(), self.bus_ramps[1].next()];
        let g = bus_gains[AudioBus::Music.index()];
        let mut mixed = StereoFrame::new(
            bounded_sample(music.left) * g,
            bounded_sample(music.right) * g,
        );
        for voice in &mut self.voices {
            let sample = voice.next(&self.bank);
            let bus_gain = bus_gains[voice.bus.index()];
            mixed.left += sample.left * bus_gain;
            mixed.right += sample.right * bus_gain;
        }
        let gain = self.master.next();
        StereoFrame::new(mixed.left * gain, mixed.right * gain)
    }

    /// Overwrites a stereo frame slice with mixed output.
    pub fn mix(&mut self, out: &mut [StereoFrame]) {
        for frame in out {
            *frame = self.next_frame();
        }
    }

    /// Overwrites interleaved stereo `f32` output.
    ///
    /// A trailing unpaired sample, if supplied, is set to zero.
    pub fn mix_interleaved(&mut self, out: &mut [f32]) {
        let (chunks, remainder) = out.as_chunks_mut::<CHANNELS>();
        for chunk in chunks {
            let frame = self.next_frame();
            chunk[0] = frame.left;
            chunk[1] = frame.right;
        }
        remainder.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank_with(samples: &[f32]) -> (Arc<ClipBank>, ClipId) {
        let mut bank = ClipBank::new();
        let id = bank
            .add_samples(samples.to_vec().into_boxed_slice())
            .unwrap();
        (bank.into_shared(), id)
    }

    #[test]
    fn silence_overwrites_output_and_odd_sample() {
        let (bank, _) = bank_with(&[1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        let mut output = [1.0; 5];
        mixer.mix_interleaved(&mut output);
        assert_eq!(output, [0.0; 5]);
        assert_eq!(mixer.active_voices(), 0);
    }

    #[test]
    fn a_zero_sample_rate_falls_back_to_the_default() {
        let (bank, _) = bank_with(&[1.0, 1.0]);
        let mut mixer = Mixer::new(0, bank);
        assert_eq!(mixer.sample_rate(), DEFAULT_SAMPLE_RATE);
        mixer.set_sample_rate(0);
        assert_eq!(mixer.sample_rate(), DEFAULT_SAMPLE_RATE);
    }

    #[test]
    fn gain_ramps_from_zero_without_an_initial_click() {
        let (bank, clip) = bank_with(&[1.0, 1.0, 1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.set_master_gain(1.0);
        mixer.play(clip, 1.0, true);
        let first = mixer.next_frame();
        assert_eq!(first, StereoFrame::SILENCE);
        let second = mixer.next_frame();
        assert!(second.left > 0.0 && second.left < 0.1);
    }

    #[test]
    fn linear_interpolation_matches_half_rate_positions() {
        let (bank, clip) = bank_with(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0]);
        let mut mixer = Mixer::new(96_000, bank);
        mixer.set_master_gain(1.0);
        mixer.play(clip, 1.0, true);
        let mut output = [StereoFrame::SILENCE; 5];
        mixer.mix(&mut output);
        let voice_gain = 1.0 / GAIN_RAMP_FRAMES as f32;
        let master_gain = 0.8 + 0.2 * voice_gain;
        assert!((output[1].left - 0.5 * voice_gain * master_gain).abs() < 1.0e-6);
        assert!(output[2].left > output[1].left);
    }

    #[test]
    fn one_shot_ends_and_music_wraps() {
        let (bank, clip) = bank_with(&[1.0, 1.0, 1.0, 1.0]);
        let mut once = Mixer::new(48_000, Arc::clone(&bank));
        once.play(clip, 1.0, false);
        once.mix(&mut [StereoFrame::SILENCE; 2]);
        assert_eq!(once.active_voices(), 0);

        let mut music = Mixer::new(48_000, bank);
        music.play(clip, 1.0, true);
        music.mix(&mut [StereoFrame::SILENCE; 100]);
        assert_eq!(music.active_voices(), 1);
    }

    #[test]
    fn stopping_is_a_ramp_and_eventually_frees_voice() {
        let (bank, clip) = bank_with(&[1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.set_master_gain(1.0);
        mixer.play(clip, 1.0, true);
        mixer.mix(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES]);
        mixer.stop_clip(clip);
        let before = mixer.next_frame().left;
        let after = mixer.next_frame().left;
        assert!(after < before && after > 0.0);
        mixer.mix(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES]);
        assert_eq!(mixer.active_voices(), 0);
    }

    #[test]
    fn voice_capacity_is_fixed_and_output_is_clamped() {
        let (bank, clip) = bank_with(&[1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.set_master_gain(1.0);
        for _ in 0..MAX_VOICES + 10 {
            mixer.play(clip, 1.0, true);
        }
        assert_eq!(mixer.active_voices(), MAX_VOICES);
        let frame = mixer.next_frame();
        assert!((-1.0..=1.0).contains(&frame.left));
    }

    #[test]
    fn sample_rate_changes_active_voice_steps() {
        let (bank, clip) = bank_with(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.play(clip, 1.0, true);
        mixer.set_sample_rate(24_000);
        mixer.mix(&mut [StereoFrame::SILENCE; 3]);
        assert_eq!(mixer.sample_rate(), 24_000);
        assert_eq!(mixer.active_voices(), 1);
    }
}

#[cfg(test)]
mod safety_tests;
