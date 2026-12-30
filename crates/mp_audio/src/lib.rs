//! Real-time, allocation-free stereo playback for MindPalace.
//!
//! Clips are generated or decoded on the game thread as 48 kHz interleaved
//! stereo `f32` data, stored in an immutable [`ClipBank`], and shared with the
//! callback through [`Arc`]. [`AudioHandle`] owns a 256-slot [`rtrb`] producer
//! and the platform stream. The callback exclusively owns [`MixState`], its
//! consumer, and a fixed [`Mixer`] with 32 voices.
//!
//! Playback uses linear resampling and short gain ramps. Rendering, command
//! consumption, and sample-format conversion perform no heap allocation.
//!
//! Primary types: [`AudioHandle`], [`AudioError`], [`ClipBank`], [`Mixer`],
//! [`AudioClock`], [`MusicStream`], and [`StereoFrame`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

mod backend;
mod bus;
pub mod clip;
pub mod clock;
pub mod cue_queue;
pub mod ladder;
pub mod mixer;
pub mod offline;
pub mod ogg;
pub mod resample;
pub mod sfx;
pub mod spatial;
pub mod state;
pub mod stream;
pub mod synth;
mod synth_builders;
mod synth_math;
pub mod wav;
pub mod wav_encode;

pub use backend::BackendKind;
pub use clip::{Clip, ClipBank, ClipError, ClipId, MAX_CLIP_FRAMES};
pub use clock::AudioClock;
pub use cue_queue::{AudioCue, AudioCueQueue, MAX_AUDIO_CUES};
pub use ladder::{ComboLadderConfig, ComboPitchLadder, CooldownGate};
pub use mixer::{AudioBus, GAIN_RAMP_FRAMES, MAX_VOICES, Mixer};
pub use offline::{
    AUDIO_FRAMES_PER_TICK, MAX_AUDIO_VERIFY_FRAMES, OfflineAudioReport, render_offline_hash,
};
pub use ogg::{OggError, VorbisReader, decode_ogg, decode_ogg_clip};
pub use sfx::{SfxPreset, bake_sfx_preset};
pub use spatial::{
    AttenuationModel, SpatialAudioConfig, SpatialMix, compute_spatial_2d, compute_spatial_3d,
};
pub use state::{AudioCommand, COMMAND_CAPACITY, MAX_PENDING_PLAYS, MixState};
pub use stream::{MusicStream, STREAM_RING_FRAMES, StreamFeed, StreamSink};
pub use synth::{
    Adsr, AdsrEnvelope, Chord, MAX_ADSR_SECS, MAX_NOTE_SECS, MAX_SYNTH_FREQ_HZ, MIN_NOTE_SECS,
    MIN_SYNTH_FREQ_HZ, Scale, SynthNote, SynthVoiceState, Waveform, bake_synth_clip, chord_midi,
    midi_to_hz, noise_burst, scale_midi, semitone_ratio, tone_sweep,
};
pub use wav::{WavError, decode_wav};
pub use wav_encode::encode_wav_pcm16;

use backend::{Backend, StreamFlags};
use rtrb::{Producer, PushError, RingBuffer};
#[cfg(target_os = "android")]
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
/// The source sample rate required for every clip.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;
/// The number of interleaved channels in every clip.
pub const CHANNELS: usize = 2;

/// One stereo sample frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StereoFrame {
    /// Left-channel amplitude.
    pub left: f32,
    /// Right-channel amplitude.
    pub right: f32,
}

#[inline]
pub(crate) fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
impl StereoFrame {
    /// A silent frame.
    pub const SILENCE: Self = Self {
        left: 0.0,
        right: 0.0,
    };

    /// Creates a frame from left and right amplitudes.
    pub const fn new(left: f32, right: f32) -> Self {
        Self { left, right }
    }

    /// Clamps both channels to the device-safe range `-1.0..=1.0`.
    pub fn clamped(self) -> Self {
        Self {
            left: finite(self.left, 0.0).clamp(-1.0, 1.0),
            right: finite(self.right, 0.0).clamp(-1.0, 1.0),
        }
    }
}

/// An audio initialization, stream-control, or command-queue error.
#[derive(Debug)]
pub enum AudioError {
    /// No default output device is available.
    NoOutputDevice,
    /// The command ring is full; retry after the callback drains it.
    CommandQueueFull,
    /// A backend operation failed with a descriptive error.
    Backend(String),
    /// A native AAudio operation returned this result code.
    BackendCode(i32),
    /// The host selected a sample format this crate does not support.
    #[cfg(all(
        feature = "desktop-cpal",
        not(any(
            target_os = "android",
            all(target_arch = "wasm32", target_os = "unknown")
        ))
    ))]
    UnsupportedSampleFormat(cpal::SampleFormat),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOutputDevice => f.write_str("no default audio output device"),
            Self::CommandQueueFull => f.write_str("audio command queue is full"),
            Self::Backend(message) => write!(f, "audio backend error: {message}"),
            Self::BackendCode(code) => write!(f, "AAudio error code {code}"),
            #[cfg(all(
                feature = "desktop-cpal",
                not(any(
                    target_os = "android",
                    all(target_arch = "wasm32", target_os = "unknown")
                ))
            ))]
            Self::UnsupportedSampleFormat(format) => {
                write!(f, "unsupported audio sample format: {format:?}")
            }
        }
    }
}

impl std::error::Error for AudioError {}

/// The game-thread owner of the command producer and native output stream.
///
/// Push commands with [`send`](Self::send) or the convenience methods. The
/// queue never blocks. Pause and resume control the device without flushing
/// queued commands. On Android, resuming after a disconnect stops/closes the
/// old stream and reopens it on this calling thread, never in the error
/// callback.
pub struct AudioHandle {
    // Backend must be dropped before callback state and flags. Rust drops
    // struct fields in declaration order.
    backend: Backend,
    // Android keeps the callback state behind `UnsafeCell`: the audio thread
    // mutates it through a raw pointer, so the game thread must never build a
    // `&mut MixState` while a stream is open. Host backends move the state into
    // the stream instead.
    #[cfg(target_os = "android")]
    state: Option<Box<UnsafeCell<MixState>>>,
    #[cfg(not(target_os = "android"))]
    state: Option<Box<MixState>>,
    flags: Arc<StreamFlags>,
    commands: Producer<AudioCommand>,
    /// Writing half of the music stream ring; taken by the one active stream.
    discard_through: Arc<AtomicU64>,
    stream_feed: Option<StreamFeed>,
    clock: Arc<AudioClock>,
    sample_rate: u32,
    /// Count of scheduled plays the callback rejected because every pending
    /// slot was full. Written by the audio thread, read by the game thread.
    dropped: Arc<AtomicU64>,
}

impl AudioHandle {
    /// Opens the platform output and starts playback.
    ///
    /// Android uses direct AAudio FFI; other native targets with `desktop-cpal`
    /// enabled use the host's default `cpal` output at its actual sample rate
    /// and sample format. When built without `desktop-cpal` on desktop targets,
    /// this falls back cleanly to [`Self::null`].
    #[cfg(any(
        target_os = "android",
        all(
            feature = "desktop-cpal",
            not(all(target_arch = "wasm32", target_os = "unknown"))
        )
    ))]
    pub fn new(bank: Arc<ClipBank>) -> Result<Self, AudioError> {
        let (producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
        let discard_through = Arc::new(AtomicU64::new(0));
        let (stream_feed, stream_sink) = RingBuffer::new(STREAM_RING_FRAMES);
        let flags = Arc::new(StreamFlags::new());
        let clock = Arc::new(AudioClock::new(DEFAULT_SAMPLE_RATE));
        let dropped = Arc::new(AtomicU64::new(0));

        #[cfg(not(target_os = "android"))]
        let (backend, state, sample_rate, latency_frames) = {
            let mut state = MixState::with_clock_and_drops(
                consumer,
                bank,
                DEFAULT_SAMPLE_RATE,
                Arc::clone(&clock),
                Arc::clone(&dropped),
            );
            state.attach_stream(StreamSink::shared(
                stream_sink,
                1.0,
                discard_through.clone(),
            ));
            let (backend, sample_rate, latency_frames) = Backend::open(state, Arc::clone(&flags))?;
            (backend, None, sample_rate, latency_frames)
        };
        #[cfg(target_os = "android")]
        let (backend, state, sample_rate, latency_frames) = {
            let state = Box::new(UnsafeCell::new(MixState::with_clock_and_drops(
                consumer,
                bank,
                DEFAULT_SAMPLE_RATE,
                Arc::clone(&clock),
                Arc::clone(&dropped),
            )));
            // SAFETY: the stream does not exist yet, so this thread uniquely
            // owns the callback state.
            unsafe {
                (*state.get()).attach_stream(StreamSink::shared(
                    stream_sink,
                    1.0,
                    discard_through.clone(),
                ))
            };
            let (backend, sample_rate, latency_frames) = Backend::open(state.get(), &flags)?;
            // SAFETY: the stream exists but has not been started, so no AAudio
            // callback can read the mixer yet.
            unsafe { (*state.get()).mixer_mut().set_sample_rate(sample_rate) };
            (backend, Some(state), sample_rate, latency_frames)
        };
        clock.set_sample_rate(sample_rate);
        clock.set_latency_frames(latency_frames);

        let handle = Self {
            backend,
            state,
            flags,
            commands: producer,
            discard_through,
            stream_feed: Some(StreamFeed::with_sample_rate(stream_feed, sample_rate)),
            clock,
            sample_rate,
            dropped,
        };
        #[cfg(not(target_os = "android"))]
        let handle = {
            let mut handle = handle;
            handle.backend.resume()?;
            handle.flags.running.store(true, Ordering::Release);
            handle
        };
        Ok(handle)
    }

    /// Falls back cleanly to [`Self::null`] when `desktop-cpal` is disabled on desktop targets.
    #[cfg(all(
        not(feature = "desktop-cpal"),
        not(target_os = "android"),
        not(all(target_arch = "wasm32", target_os = "unknown"))
    ))]
    pub fn new(bank: Arc<ClipBank>) -> Result<Self, AudioError> {
        Ok(Self::null(bank))
    }

    /// Returns [`AudioError::NoOutputDevice`] on the browser target.
    /// Use [`Self::null`] and [`Self::render_null`] for externally driven output.
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    pub fn new(bank: Arc<ClipBank>) -> Result<Self, AudioError> {
        drop(bank);
        Err(AudioError::NoOutputDevice)
    }

    /// Creates a headless handle with no operating-system audio stream.
    ///
    /// Commands still use the same bounded ring. Use [`MixState`] directly when
    /// deterministic headless rendering is required.
    pub fn null(bank: Arc<ClipBank>) -> Self {
        let (producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
        let discard_through = Arc::new(AtomicU64::new(0));
        let (stream_feed, stream_sink) = RingBuffer::new(STREAM_RING_FRAMES);
        let clock = Arc::new(AudioClock::new(DEFAULT_SAMPLE_RATE));
        let dropped = Arc::new(AtomicU64::new(0));
        let mut state_value = MixState::with_clock_and_drops(
            consumer,
            bank,
            DEFAULT_SAMPLE_RATE,
            Arc::clone(&clock),
            Arc::clone(&dropped),
        );
        state_value.attach_stream(StreamSink::shared(
            stream_sink,
            1.0,
            discard_through.clone(),
        ));
        #[cfg(target_os = "android")]
        let state = Some(Box::new(UnsafeCell::new(state_value)));
        #[cfg(not(target_os = "android"))]
        let state = Some(Box::new(state_value));
        let flags = Arc::new(StreamFlags::new());
        flags.running.store(true, Ordering::Release);
        Self {
            backend: Backend::Null,
            state,
            flags,
            commands: producer,
            discard_through,
            stream_feed: Some(StreamFeed::with_sample_rate(
                stream_feed,
                DEFAULT_SAMPLE_RATE,
            )),
            clock,
            sample_rate: DEFAULT_SAMPLE_RATE,
            dropped,
        }
    }

    /// Scheduled `play_at_frame` requests rejected because
    /// [`MAX_PENDING_PLAYS`] were already waiting.
    ///
    /// Always `0` on a healthy device; a rising count means the game schedules
    /// more future sounds than the engine can hold.
    pub fn dropped_scheduled(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Sends one command, returning [`AudioError::CommandQueueFull`] if full.
    pub fn send(&mut self, command: AudioCommand) -> Result<(), AudioError> {
        match self.commands.push(command) {
            Ok(()) => Ok(()),
            Err(PushError::Full(_)) => Err(AudioError::CommandQueueFull),
        }
    }

    /// Queues one-shot clip playback.
    pub fn play(&mut self, clip: ClipId, gain: f32) -> Result<(), AudioError> {
        self.send(AudioCommand::Play { clip, gain })
    }

    /// Queues music playback with explicit looping behavior.
    pub fn play_music(&mut self, clip: ClipId, gain: f32, looping: bool) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayMusic {
            clip,
            gain,
            looping,
        })
    }

    /// Queues a smooth clip-gain change.
    pub fn set_clip_gain(&mut self, clip: ClipId, gain: f32) -> Result<(), AudioError> {
        self.send(AudioCommand::SetClipGain { clip, gain })
    }

    /// Queues a smooth master-gain change.
    pub fn set_master_gain(&mut self, gain: f32) -> Result<(), AudioError> {
        self.send(AudioCommand::SetMasterGain { gain })
    }

    /// Queues a click-free stop for all voices playing `clip`.
    pub fn stop_clip(&mut self, clip: ClipId) -> Result<(), AudioError> {
        self.send(AudioCommand::StopClip { clip })
    }

    /// Queues a click-free stop for every voice.
    pub fn stop_all(&mut self) -> Result<(), AudioError> {
        self.send(AudioCommand::StopAll)
    }

    /// Takes the writing half of the music stream ring.
    ///
    /// Only one stream can feed the mixer at a time; a second call returns
    /// `None` until the producer is dropped. Pass it to
    /// [`MusicStream::open_ogg`](crate::MusicStream::open_ogg).
    pub fn take_stream_feed(&mut self) -> Option<StreamFeed> {
        let mut feed = self.stream_feed.take()?;
        feed.set_sample_rate(self.sample_rate);
        Some(feed)
    }

    /// Return ownership even on queue overflow. The callback also observes the
    /// boundary directly, so a full command queue cannot resurrect old samples.
    pub fn return_stream_feed(&mut self, mut feed: StreamFeed) {
        let discard_through = feed.published;
        self.discard_through
            .store(discard_through, Ordering::Release);
        feed.set_sample_rate(self.sample_rate);
        self.stream_feed = Some(feed);
        if let Err(error) = self.send(AudioCommand::StopStream { discard_through }) {
            log::debug!("stream feed restored through discard boundary: {error}");
        }
    }

    /// The shared clock the audio callback counts frames into.
    pub fn clock(&self) -> &Arc<AudioClock> {
        &self.clock
    }

    /// Audible playback position in microseconds (device latency removed).
    pub fn audible_time_us(&self) -> i64 {
        self.clock.audible_time_us()
    }

    /// Calibrates the clock for a device that reports frames late.
    pub fn set_calibration_offset_ms(&self, millis: i32) {
        self.clock.set_calibration_offset_ms(millis);
    }

    /// Device buffer depth in frames, as reported when the stream opened.
    pub fn latency_frames(&self) -> u32 {
        self.clock.latency_frames()
    }

    /// Queues a clip to start once the device has rendered `at_frame` frames.
    ///
    /// Use [`AudioHandle::clock`]`().frames_rendered()` plus a look-ahead to
    /// schedule a sound that will line up with a visual event.
    pub fn play_at_frame(
        &mut self,
        clip: ClipId,
        gain: f32,
        at_frame: u64,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayAt {
            clip,
            bus: AudioBus::Sfx,
            gain,
            pitch: 1.0,
            looping: false,
            at_frame,
        })
    }

    /// Queues music to start once the device has rendered `at_frame` frames.
    pub fn play_music_at_frame(
        &mut self,
        clip: ClipId,
        gain: f32,
        looping: bool,
        at_frame: u64,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayAt {
            clip,
            bus: AudioBus::Music,
            gain,
            pitch: 1.0,
            looping,
            at_frame,
        })
    }

    /// Queues a procedural synth note on `bus`.
    pub fn play_note(&mut self, note: SynthNote, bus: AudioBus) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayNote { note, bus })
    }

    /// Queues a procedural synth note to start once `at_frame` frames have rendered.
    pub fn play_note_at_frame(
        &mut self,
        note: SynthNote,
        bus: AudioBus,
        at_frame: u64,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PlayNoteAt {
            note,
            bus,
            at_frame,
        })
    }

    /// Pauses output without clearing voices or queued commands.
    pub fn pause(&mut self) -> Result<(), AudioError> {
        self.backend.pause()?;
        self.flags.running.store(false, Ordering::Release);
        Ok(())
    }

    /// Resumes output, reopening a disconnected Android stream if necessary.
    pub fn resume(&mut self) -> Result<(), AudioError> {
        #[cfg(target_os = "android")]
        self.backend.resume(
            self.state.as_ref().expect("Android retains MixState").get(),
            &self.flags,
        )?;
        #[cfg(not(target_os = "android"))]
        self.backend.resume()?;
        // A reopened stream can come back at a different rate and buffer depth.
        let (rate, latency) = self.backend.stream_timing();
        if rate > 0 {
            // Keep the public accessor in step with the clock: callers size
            // buffers from `sample_rate()`, and a stale value after an Android
            // disconnect reopens at 48 kHz instead of 44.1 kHz.
            self.sample_rate = rate;
            self.clock.set_sample_rate(rate);
            if let Some(feed) = self.stream_feed.as_mut() {
                feed.set_sample_rate(rate);
            }
        }
        self.clock.set_latency_frames(latency);
        self.flags.running.store(true, Ordering::Release);
        Ok(())
    }

    /// Renders queued commands through a headless handle.
    ///
    /// Returns `false` without modifying `out` when this handle owns a real
    /// device stream. For a null handle, it overwrites `out` and returns `true`.
    pub fn render_null(&mut self, out: &mut [f32]) -> bool {
        if !matches!(self.backend, Backend::Null) {
            return false;
        }
        #[cfg(target_os = "android")]
        {
            let state = self
                .state
                .as_ref()
                .expect("null handles retain MixState")
                .get();
            // SAFETY: the Null backend never opens an AAudio stream, so this
            // thread is the only owner of the callback state.
            unsafe { (*state).process_interleaved(out) };
        }
        #[cfg(not(target_os = "android"))]
        self.state
            .as_deref_mut()
            .expect("null handles retain MixState")
            .process_interleaved(out);
        true
    }

    /// Returns the selected backend technology.
    pub fn backend_kind(&self) -> BackendKind {
        self.backend.kind()
    }

    /// Returns the actual output sample rate selected by the device.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Returns whether playback is currently requested to be running.
    pub fn is_running(&self) -> bool {
        self.flags.running.load(Ordering::Acquire)
    }

    /// Returns whether a backend error callback reported a disconnected stream.
    pub fn is_disconnected(&self) -> bool {
        self.flags.disconnected.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_frame_clamps_both_channels() {
        assert_eq!(
            StereoFrame::new(-2.0, 2.0).clamped(),
            StereoFrame::new(-1.0, 1.0)
        );
    }

    #[test]
    fn null_handle_supports_lifecycle_and_rendering() {
        let mut bank = ClipBank::new();
        let clip = bank.add_samples(Box::new([1.0, 1.0])).unwrap();
        let mut audio = AudioHandle::null(bank.into_shared());
        assert_eq!(audio.backend_kind(), BackendKind::Null);
        assert_eq!(audio.sample_rate(), DEFAULT_SAMPLE_RATE);
        assert!(audio.is_running());
        assert!(!audio.is_disconnected());
        audio.play_music(clip, 1.0, true).unwrap();
        audio.set_master_gain(1.0).unwrap();
        audio.pause().unwrap();
        assert!(!audio.is_running());
        audio.resume().unwrap();
        let mut output = [0.0; 8];
        assert!(audio.render_null(&mut output));
        assert!(output.iter().any(|sample| *sample > 0.0));
        audio.stop_all().unwrap();
        assert!(audio.render_null(&mut [0.0; (GAIN_RAMP_FRAMES + 2) * 2]));
    }

    #[cfg(all(
        not(feature = "desktop-cpal"),
        not(target_os = "android"),
        not(all(target_arch = "wasm32", target_os = "unknown"))
    ))]
    #[test]
    fn desktop_without_cpal_falls_back_to_null_backend() {
        let bank = ClipBank::new().into_shared();
        let audio = AudioHandle::new(bank).expect("null fallback succeeds");
        assert_eq!(audio.backend_kind(), BackendKind::Null);
    }
}
