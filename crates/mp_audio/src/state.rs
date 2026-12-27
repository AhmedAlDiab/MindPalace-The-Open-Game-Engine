//! Real-time callback state and lock-free command consumption.

use crate::clock::AudioClock;
use crate::mixer::AudioBus;
use crate::stream::StreamSink;
use crate::synth::SynthNote;
use crate::{ClipBank, ClipId, Mixer, StereoFrame};
use rtrb::Consumer;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The number of command slots allocated in the game/audio ring buffer.
pub const COMMAND_CAPACITY: usize = 256;
/// Scheduled plays that can wait for their start frame at once.
pub const MAX_PENDING_PLAYS: usize = 32;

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
        /// Clip.
        clip: ClipId,
        /// Bus.
        bus: AudioBus,
        /// Gain.
        gain: f32,
        /// Pitch.
        pitch: f32,
        /// Whether looping is enabled.
        looping: bool,
    },
    /// Ramped bus gain change (keeps mute state).
    SetBusGain {
        /// Bus.
        bus: AudioBus,
        /// Gain.
        gain: f32,
    },
    /// Ramped bus mute/unmute.
    SetBusMuted {
        /// Bus.
        bus: AudioBus,
        /// Whether muted is enabled.
        muted: bool,
    },
    /// Drops only the stopped track?s remaining frames.
    ///
    /// Sent when a stream stops or restarts, so the next track never starts
    /// with the previous track's tail.
    StopStream {
        /// Discard through.
        discard_through: u64,
    },
    /// Starts a clip once the device has rendered `at_frame` frames.
    ///
    /// Scheduling resolution is one callback buffer: the play starts at the
    /// first callback boundary at or after `at_frame`.
    PlayAt {
        /// Clip.
        clip: ClipId,
        /// Bus.
        bus: AudioBus,
        /// Gain.
        gain: f32,
        /// Pitch.
        pitch: f32,
        /// Whether looping is enabled.
        looping: bool,
        /// At frame.
        at_frame: u64,
    },
    /// Plays a procedural synth note immediately on `bus`.
    PlayNote {
        /// Note.
        note: SynthNote,
        /// Bus.
        bus: AudioBus,
    },
    /// Plays a procedural synth note once `at_frame` frames have rendered.
    PlayNoteAt {
        /// Note.
        note: SynthNote,
        /// Bus.
        bus: AudioBus,
        /// At frame.
        at_frame: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PendingSource {
    Clip {
        clip: ClipId,
        gain: f32,
        pitch: f32,
        looping: bool,
    },
    Note(SynthNote),
}

/// One play waiting for its start frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingPlay {
    at_frame: u64,
    bus: AudioBus,
    source: PendingSource,
}

/// State owned exclusively by the audio callback.
///
/// The consumer, 32-voice mixer, immutable clip bank, and gain state all live
/// here. Moving this value into a backend callback keeps these resources off
/// the game thread and makes callback allocation unnecessary.
pub struct MixState {
    commands: Consumer<AudioCommand>,
    mixer: Mixer,
    clock: Arc<AudioClock>,
    pending: [Option<PendingPlay>; MAX_PENDING_PLAYS],
    sink: Option<StreamSink>,
    /// Scheduled plays rejected because every pending slot was taken. Shared
    /// with [`crate::AudioHandle`] so the game thread can read it without a lock.
    dropped: Arc<AtomicU64>,
}

impl MixState {
    /// Creates callback state from the receiving half of a command ring.
    pub fn new(commands: Consumer<AudioCommand>, bank: Arc<ClipBank>, sample_rate: u32) -> Self {
        Self::with_clock(
            commands,
            bank,
            sample_rate,
            Arc::new(AudioClock::new(sample_rate)),
        )
    }

    /// Creates callback state that reports into a shared clock.
    ///
    /// The handle keeps its own `Arc` to the same clock so the game thread can
    /// read [`AudioClock::audible_time_us`] while the callback counts frames.
    pub fn with_clock(
        commands: Consumer<AudioCommand>,
        bank: Arc<ClipBank>,
        sample_rate: u32,
        clock: Arc<AudioClock>,
    ) -> Self {
        Self::with_clock_and_drops(
            commands,
            bank,
            sample_rate,
            clock,
            Arc::new(AtomicU64::new(0)),
        )
    }

    /// Like [`MixState::with_clock`], but shares a drop counter with the
    /// owning [`crate::AudioHandle`].
    pub fn with_clock_and_drops(
        commands: Consumer<AudioCommand>,
        bank: Arc<ClipBank>,
        sample_rate: u32,
        clock: Arc<AudioClock>,
        dropped: Arc<AtomicU64>,
    ) -> Self {
        Self {
            commands,
            mixer: Mixer::new(sample_rate, bank),
            clock,
            pending: [None; MAX_PENDING_PLAYS],
            sink: None,
            dropped,
        }
    }

    /// Attaches the receiving half of the music stream ring.
    pub fn attach_stream(&mut self, sink: StreamSink) {
        self.sink = Some(sink);
    }

    /// The shared playback clock.
    pub fn clock(&self) -> &Arc<AudioClock> {
        &self.clock
    }

    /// Scheduled plays rejected because the pending table was full.
    pub fn dropped_scheduled(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// The attached stream sink, if any.
    pub fn stream_sink(&self) -> Option<&StreamSink> {
        self.sink.as_ref()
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
        if let Some(sink) = self.sink.as_mut() {
            sink.snapshot_discard_boundary();
        }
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
                AudioCommand::StopStream { discard_through } => {
                    if let Some(sink) = self.sink.as_mut() {
                        sink.discard(discard_through);
                    }
                }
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
                AudioCommand::PlayAt {
                    clip,
                    bus,
                    gain,
                    pitch,
                    looping,
                    at_frame,
                } => self.schedule(PendingPlay {
                    at_frame,
                    bus,
                    source: PendingSource::Clip {
                        clip,
                        gain,
                        pitch,
                        looping,
                    },
                }),
                AudioCommand::PlayNote { note, bus } => self.mixer.play_note(note, bus),
                AudioCommand::PlayNoteAt {
                    note,
                    bus,
                    at_frame,
                } => self.schedule(PendingPlay {
                    at_frame,
                    bus,
                    source: PendingSource::Note(note),
                }),
            }
        }
        self.start_due();
    }

    /// Queues a scheduled play. A full table counts the drop instead of
    /// silently discarding the request.
    fn schedule(&mut self, play: PendingPlay) {
        if let Some(slot) = self.pending.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(play);
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Starts every pending play whose frame has been rendered.
    ///
    /// Runs once per callback, so `at_frame` is honoured to within one device
    /// buffer. Slots are compacted so the array never leaks a hole.
    fn start_due(&mut self) {
        let rendered = self.clock.frames_rendered();
        for slot in &mut self.pending {
            if let Some(play) = *slot
                && rendered >= play.at_frame
            {
                match play.source {
                    PendingSource::Clip {
                        clip,
                        gain,
                        pitch,
                        looping,
                    } => {
                        self.mixer.play_on_bus(clip, play.bus, gain, pitch, looping);
                    }
                    PendingSource::Note(note) => {
                        self.mixer.play_note(note, play.bus);
                    }
                }
                *slot = None;
            }
        }
    }

    /// Drains commands and overwrites interleaved stereo output.
    pub fn process_interleaved(&mut self, out: &mut [f32]) {
        self.process_commands();
        let (chunks, remainder) = out.as_chunks_mut::<2>();
        for chunk in chunks {
            let frame = self.next_frame();
            chunk[0] = frame.left;
            chunk[1] = frame.right;
        }
        remainder.fill(0.0);
    }

    /// Drains commands and overwrites stereo frame output.
    pub fn process(&mut self, out: &mut [StereoFrame]) {
        self.process_commands();
        for frame in out {
            *frame = self.next_frame();
        }
    }

    /// Produces the next frame after commands have been drained.
    ///
    /// Backends with non-stereo or non-`f32` buffers call
    /// [`process_commands`](Self::process_commands) once per callback and this
    /// method once per frame, converting directly into the device buffer. The
    /// clock counts every frame, including music routed through the Music bus.
    pub fn next_frame(&mut self) -> StereoFrame {
        let music = self
            .sink
            .as_mut()
            .map_or(StereoFrame::SILENCE, StreamSink::next_frame_in_callback);
        self.clock.on_frames_rendered(1);
        self.mixer.mix_frame(music)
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
    fn a_full_pending_table_counts_scheduled_drops() {
        let (mut producer, mut state, clip) = fixture();
        for index in 0..(MAX_PENDING_PLAYS + 3) {
            producer
                .push(AudioCommand::PlayAt {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 1.0,
                    pitch: 1.0,
                    looping: false,
                    at_frame: u64::MAX - index as u64,
                })
                .unwrap();
        }
        state.process_commands();
        assert_eq!(state.dropped_scheduled(), 3);
        assert_eq!(state.pending.iter().flatten().count(), MAX_PENDING_PLAYS);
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
