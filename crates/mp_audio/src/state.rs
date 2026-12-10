//! Real-time callback state and lock-free command consumption.

use crate::mixer::AudioBus;
use crate::{ClipBank, ClipId, Mixer, StereoFrame};
use rtrb::Consumer;
use std::sync::Arc;

/// The number of command slots allocated in the game/audio ring buffer.
pub const COMMAND_CAPACITY: usize = 256;

/// A fixed-size command sent from the game thread to the audio thread.
///
/// Commands contain no owned heap data. A full queue rejects a command instead
/// of blocking or allocating; the producer remains usable for later commands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioCommand {
    /// Plays a clip once at the supplied linear gain.
    Play {
        /// Clip to play.
        clip: ClipId,
        /// Linear voice gain, clamped by the mixer to `0.0..=1.0`.
        gain: f32,
    },
    /// Plays music with explicit `looping` behavior.
    PlayMusic {
        /// Clip to play.
        clip: ClipId,
        /// Linear voice gain, clamped by the mixer to `0.0..=1.0`.
        gain: f32,
        /// Whether the clip wraps at its end.
        looping: bool,
    },
    /// Smoothly changes the gain of all voices playing this clip.
    SetClipGain {
        /// Clip whose voices should change.
        clip: ClipId,
        /// New target gain.
        gain: f32,
    },
    /// Smoothly stops all voices playing this clip.
    StopClip {
        /// Clip to stop.
        clip: ClipId,
    },
    /// Smoothly stops all voices.
    StopAll,
    /// Smoothly changes the master gain.
    SetMasterGain {
        /// New target master gain.
        gain: f32,
    },
    /// Plays a clip on a bus with pitch variation.
    PlayOnBus {
        clip: ClipId,
        bus: AudioBus,
        gain: f32,
        pitch: f32,
        looping: bool,
    },
    /// Ramped bus gain change (keeps mute state).
    SetBusGain { bus: AudioBus, gain: f32 },
    /// Ramped bus mute/unmute.
    SetBusMuted { bus: AudioBus, muted: bool },
}

/// State owned exclusively by the audio callback.
///
/// The consumer, 32-voice mixer, immutable clip bank, and gain state all live
/// here. Moving this value into a backend callback keeps these resources off
/// the game thread and makes callback allocation unnecessary.
pub struct MixState {
    commands: Consumer<AudioCommand>,
    mixer: Mixer,
}

impl MixState {
    /// Creates callback state from the receiving half of a command ring.
    pub fn new(commands: Consumer<AudioCommand>, bank: Arc<ClipBank>, sample_rate: u32) -> Self {
        Self {
            commands,
            mixer: Mixer::new(sample_rate, bank),
        }
    }

    /// Returns the underlying mixer for inspection or direct headless control.
    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Returns mutable mixer access for headless rendering and tests.
    pub fn mixer_mut(&mut self) -> &mut Mixer {
        &mut self.mixer
    }

    /// Drains all currently available commands without blocking.
    pub fn process_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                AudioCommand::Play { clip, gain } => self.mixer.play(clip, gain, false),
                AudioCommand::PlayMusic {
                    clip,
                    gain,
                    looping,
                } => self
                    .mixer
                    .play_on_bus(clip, AudioBus::Music, gain, 1.0, looping),
                AudioCommand::SetClipGain { clip, gain } => {
                    self.mixer.set_clip_gain(clip, gain);
                }
                AudioCommand::StopClip { clip } => self.mixer.stop_clip(clip),
                AudioCommand::StopAll => self.mixer.stop_all(),
                AudioCommand::SetMasterGain { gain } => self.mixer.set_master_gain(gain),
                AudioCommand::PlayOnBus {
                    clip,
                    bus,
                    gain,
                    pitch,
                    looping,
                } => self.mixer.play_on_bus(clip, bus, gain, pitch, looping),
                AudioCommand::SetBusGain { bus, gain } => self.mixer.set_bus_gain(bus, gain),
                AudioCommand::SetBusMuted { bus, muted } => self.mixer.set_bus_muted(bus, muted),
            }
        }
    }

    /// Drains commands and overwrites interleaved stereo output.
    pub fn process_interleaved(&mut self, out: &mut [f32]) {
        self.process_commands();
        self.mixer.mix_interleaved(out);
    }

    /// Drains commands and overwrites stereo frame output.
    pub fn process(&mut self, out: &mut [StereoFrame]) {
        self.process_commands();
        self.mixer.mix(out);
    }

    /// Produces the next frame after commands have been drained.
    ///
    /// Backends with non-stereo or non-`f32` buffers call
    /// [`process_commands`](Self::process_commands) once per callback and this
    /// method once per frame, converting directly into the device buffer.
    pub fn next_frame(&mut self) -> StereoFrame {
        self.mixer.next_frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GAIN_RAMP_FRAMES;
    use rtrb::{PushError, RingBuffer};

    fn fixture() -> (rtrb::Producer<AudioCommand>, MixState, ClipId) {
        let mut bank = ClipBank::new();
        let clip = bank.add_samples(Box::new([1.0, 1.0])).unwrap();
        let (producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
        (
            producer,
            MixState::new(consumer, bank.into_shared(), 48_000),
            clip,
        )
    }

    #[test]
    fn commands_are_consumed_in_fifo_order() {
        let (mut producer, mut state, clip) = fixture();
        producer
            .push(AudioCommand::PlayMusic {
                clip,
                gain: 1.0,
                looping: true,
            })
            .unwrap();
        producer
            .push(AudioCommand::SetMasterGain { gain: 0.5 })
            .unwrap();
        producer
            .push(AudioCommand::SetClipGain { clip, gain: 0.25 })
            .unwrap();
        state.process_commands();
        assert_eq!(state.mixer().active_voices(), 1);
        assert_eq!(state.mixer().master_gain(), 0.5);
        producer.push(AudioCommand::StopAll).unwrap();
        state.process(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES + 1]);
        assert_eq!(state.mixer().active_voices(), 0);
    }

    #[test]
    fn play_music_honors_looping_false() {
        let (mut producer, mut state, clip) = fixture();
        producer
            .push(AudioCommand::PlayMusic {
                clip,
                gain: 1.0,
                looping: false,
            })
            .unwrap();
        state.process_interleaved(&mut [0.0; 4]);
        assert_eq!(state.mixer().active_voices(), 0);
    }

    #[test]
    fn full_ring_rejects_without_overwriting() {
        let (mut producer, mut state, _) = fixture();
        for _ in 0..COMMAND_CAPACITY {
            producer.push(AudioCommand::StopAll).unwrap();
        }
        assert!(matches!(
            producer.push(AudioCommand::StopAll),
            Err(PushError::Full(AudioCommand::StopAll))
        ));
        state.process_commands();
        producer.push(AudioCommand::StopAll).unwrap();
    }
}
