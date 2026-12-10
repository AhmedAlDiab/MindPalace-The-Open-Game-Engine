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

mod backend;
mod bus;
pub mod clip;
pub mod mixer;
pub mod state;
pub mod wav;

pub use backend::BackendKind;
pub use clip::{Clip, ClipBank, ClipError, ClipId};
pub use mixer::{AudioBus, GAIN_RAMP_FRAMES, MAX_VOICES, Mixer};
pub use state::{AudioCommand, COMMAND_CAPACITY, MixState};
pub use wav::{WavError, decode_wav};

use backend::{Backend, StreamFlags};
use rtrb::{Producer, PushError, RingBuffer};
#[cfg(target_os = "android")]
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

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
            left: self.left.clamp(-1.0, 1.0),
            right: self.right.clamp(-1.0, 1.0),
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
    #[cfg(not(target_os = "android"))]
    UnsupportedSampleFormat(cpal::SampleFormat),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOutputDevice => f.write_str("no default audio output device"),
            Self::CommandQueueFull => f.write_str("audio command queue is full"),
            Self::Backend(message) => write!(f, "audio backend error: {message}"),
            Self::BackendCode(code) => write!(f, "AAudio error code {code}"),
            #[cfg(not(target_os = "android"))]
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
    sample_rate: u32,
}

impl AudioHandle {
    /// Opens the platform output and starts playback.
    ///
    /// Android uses direct AAudio FFI; other targets use the host's default
    /// `cpal` output at its actual sample rate and sample format.
    pub fn new(bank: Arc<ClipBank>) -> Result<Self, AudioError> {
        let (producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
        let flags = Arc::new(StreamFlags::new());

        #[cfg(not(target_os = "android"))]
        let (backend, state, sample_rate) = {
            let state = MixState::new(consumer, bank, DEFAULT_SAMPLE_RATE);
            let (backend, sample_rate) = Backend::open(state, Arc::clone(&flags))?;
            (backend, None, sample_rate)
        };
        #[cfg(target_os = "android")]
        let (backend, state, sample_rate) = {
            let state = Box::new(UnsafeCell::new(MixState::new(
                consumer,
                bank,
                DEFAULT_SAMPLE_RATE,
            )));
            let (backend, sample_rate) = Backend::open(state.get(), &flags)?;
            // SAFETY: the stream exists but has not been started, so no AAudio
            // callback can read the mixer yet.
            unsafe { (*state.get()).mixer_mut().set_sample_rate(sample_rate) };
            (backend, Some(state), sample_rate)
        };

        let mut handle = Self {
            backend,
            state,
            flags,
            commands: producer,
            sample_rate,
        };
        #[cfg(target_os = "android")]
        handle.backend.resume(
            handle
                .state
                .as_ref()
                .expect("Android retains MixState")
                .get(),
            &handle.flags,
        )?;
        #[cfg(not(target_os = "android"))]
        handle.backend.resume()?;
        handle.flags.running.store(true, Ordering::Release);
        Ok(handle)
    }

    /// Creates a headless handle with no operating-system audio stream.
    ///
    /// Commands still use the same bounded ring. Use [`MixState`] directly when
    /// deterministic headless rendering is required.
    pub fn null(bank: Arc<ClipBank>) -> Self {
        let (producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
        #[cfg(target_os = "android")]
        let state = Some(Box::new(UnsafeCell::new(MixState::new(
            consumer,
            bank,
            DEFAULT_SAMPLE_RATE,
        ))));
        #[cfg(not(target_os = "android"))]
        let state = Some(Box::new(MixState::new(consumer, bank, DEFAULT_SAMPLE_RATE)));
        let flags = Arc::new(StreamFlags::new());
        flags.running.store(true, Ordering::Release);
        Self {
            backend: Backend::Null,
            state,
            flags,
            commands: producer,
            sample_rate: DEFAULT_SAMPLE_RATE,
        }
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
}
