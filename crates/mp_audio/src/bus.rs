//! Audio bus routing on top of the mixer: per-bus ramped gain + mute and
//! pitched voices. Gain/mute changes ramp over `GAIN_RAMP_FRAMES` exactly
//! like the master gain, so nothing clicks and nothing allocates.

use crate::mixer::{AudioBus, Mixer};
use crate::{AudioCommand, AudioError, AudioHandle, ClipId};

impl Mixer {
    /// Start a clip on `bus` at `pitch` (0.25..=4.0, clamped). Replaces the
    /// first active voice when the pool is full (same policy as `play`).
    pub fn play_on_bus(
        &mut self,
        clip: ClipId,
        bus: AudioBus,
        gain: f32,
        pitch: f32,
        looping: bool,
    ) {
        let Some(clip_data) = self.bank.get(clip) else {
            return;
        };
        if clip_data.frames() == 0 {
            return;
        }
        let slot = self
            .voices
            .iter()
            .position(|voice| !voice.active)
            .unwrap_or(0);
        self.voices[slot].start(clip, self.sample_rate, gain, looping, bus, pitch);
    }

    /// Set a bus's stored gain. When the bus is muted this updates the
    /// unmute target only — the bus stays silent until unmuted.
    pub fn set_bus_gain(&mut self, bus: AudioBus, gain: f32) {
        let g = gain.clamp(0.0, 1.0);
        self.bus_gain[bus.index()] = g;
        if !self.bus_muted[bus.index()] {
            self.bus_ramps[bus.index()].set(g);
        }
    }

    /// Mute/unmute a bus. Muting ramps to silence but keeps the stored
    /// gain; unmuting ramps smoothly back to it.
    pub fn set_bus_muted(&mut self, bus: AudioBus, muted: bool) {
        let i = bus.index();
        self.bus_muted[i] = muted;
        let target = if muted { 0.0 } else { self.bus_gain[i] };
        self.bus_ramps[i].set(target);
    }

    /// Stored (unmuted) gain target for `bus`.
    pub fn bus_gain(&self, bus: AudioBus) -> f32 {
        self.bus_gain[bus.index()]
    }

    pub fn bus_muted(&self, bus: AudioBus) -> bool {
        self.bus_muted[bus.index()]
    }
}

impl AudioHandle {
    /// Queue playback on a bus with pitch variation.
    pub fn play_on_bus(
        &mut self,
        clip: ClipId,
        bus: AudioBus,
        gain: f32,
        pitch: f32,
        looping: bool,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayOnBus {
            clip,
            bus,
            gain,
            pitch,
            looping,
        })
    }

    /// Queue a ramped bus gain change (does not unmute).
    pub fn set_bus_gain(&mut self, bus: AudioBus, gain: f32) -> Result<(), AudioError> {
        self.send(AudioCommand::SetBusGain { bus, gain })
    }

    /// Queue a bus mute/unmute (ramped in both directions).
    pub fn set_bus_muted(&mut self, bus: AudioBus, muted: bool) -> Result<(), AudioError> {
        self.send(AudioCommand::SetBusMuted { bus, muted })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClipBank, GAIN_RAMP_FRAMES, StereoFrame};
    use std::sync::Arc;

    fn bank_with(samples: &[f32]) -> (Arc<ClipBank>, ClipId) {
        let mut bank = ClipBank::new();
        let id = bank
            .add_samples(samples.to_vec().into_boxed_slice())
            .unwrap();
        (bank.into_shared(), id)
    }

    fn settle(mixer: &mut Mixer) {
        for _ in 0..=GAIN_RAMP_FRAMES {
            mixer.next_frame();
        }
    }

    #[test]
    fn mute_then_gain_change_then_unmute_ramps_to_new_gain() {
        let (bank, clip) = bank_with(&[1.0, 1.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.set_master_gain(1.0);
        mixer.play_on_bus(clip, AudioBus::Music, 1.0, 1.0, true);
        settle(&mut mixer);
        let audible = mixer.next_frame();
        assert!(audible.left > 0.5, "settled music audible: {audible:?}");

        mixer.set_bus_muted(AudioBus::Music, true);
        settle(&mut mixer);
        assert_eq!(mixer.next_frame(), StereoFrame::SILENCE, "muted bus silent");

        mixer.set_bus_gain(AudioBus::Music, 0.5);
        assert_eq!(mixer.bus_gain(AudioBus::Music), 0.5);
        assert_eq!(
            mixer.next_frame(),
            StereoFrame::SILENCE,
            "gain change while muted stays silent"
        );

        mixer.set_bus_muted(AudioBus::Music, false);
        settle(&mut mixer);
        let restored = mixer.next_frame();
        assert!(
            restored.left > 0.35 && restored.left < 0.65,
            "unmute ramps to the gain set while muted (0.5): {restored:?}"
        );
    }

    #[test]
    fn pitch_advances_voices_faster() {
        let (bank, clip) = bank_with(&[1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let mut mixer = Mixer::new(48_000, bank);
        mixer.set_master_gain(1.0);
        mixer.play_on_bus(clip, AudioBus::Sfx, 1.0, 2.0, false);
        settle(&mut mixer);
        // At pitch 2 a 4-frame clip ends after ~2 output frames at full gain.
        for _ in 0..4 {
            mixer.next_frame();
        }
        assert_eq!(mixer.active_voices(), 0);
    }
}
