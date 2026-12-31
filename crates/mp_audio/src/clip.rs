//! Immutable, pre-decoded audio clips shared with the real-time thread.

use crate::{CHANNELS, DEFAULT_SAMPLE_RATE};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A stable index into a [`ClipBank`].
///
/// IDs are valid only for the bank that created them. Commands containing an ID
/// from another bank, or an ID that is out of range, are ignored by the mixer.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct ClipId(pub u32);

/// One pre-generated, interleaved stereo clip at 48 kHz.
#[derive(Clone, Debug)]
pub struct Clip {
    samples: Box<[f32]>,
}

/// Longest clip the engine accepts, in stereo frames (30 s at 48 kHz).
///
/// A malformed or hostile Vorbis/RIFF header can claim an hour of audio; the
/// cap turns that into a clean [`ClipError::TooLong`] instead of a runaway
/// allocation on the game thread.
pub const MAX_CLIP_FRAMES: usize = DEFAULT_SAMPLE_RATE as usize * 30;

impl Clip {
    /// Creates a clip from interleaved left/right samples.
    ///
    /// The data is copied into an owned boxed slice. Generating and decoding
    /// clips is intentionally a game-thread operation, never a callback one.
    pub fn new(samples: impl AsRef<[f32]>) -> Result<Self, ClipError> {
        Self::from_boxed(samples.as_ref().to_vec().into_boxed_slice())
    }

    /// Creates a clip without copying its already-owned sample storage.
    pub fn from_boxed(samples: Box<[f32]>) -> Result<Self, ClipError> {
        if samples.is_empty() {
            return Err(ClipError::Empty);
        }
        if !samples.len().is_multiple_of(CHANNELS) {
            return Err(ClipError::NotInterleavedStereo);
        }
        if samples.len() / CHANNELS > MAX_CLIP_FRAMES {
            return Err(ClipError::TooLong);
        }
        Ok(Self { samples })
    }

    /// Returns the interleaved stereo samples.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Returns the number of stereo frames in the clip.
    pub fn frames(&self) -> usize {
        self.samples.len() / CHANNELS
    }

    /// Returns the clip's fixed source sample rate (48 kHz).
    pub const fn sample_rate(&self) -> u32 {
        DEFAULT_SAMPLE_RATE
    }
}

/// An owned collection of clips that becomes immutable when wrapped in [`Arc`].
///
/// Build the bank, share it as `Arc<ClipBank>`, and only then start audio. This
/// lets voices borrow samples without locking or allocating during playback.
#[derive(Debug, Default)]
pub struct ClipBank {
    clips: Vec<Clip>,
    names: BTreeMap<String, ClipId>,
}

impl ClipBank {
    /// Creates an empty clip bank.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an owned clip and returns its stable ID.
    ///
    /// Logs a warning when the registered clip contains only silence (`peak == 0.0`).
    pub fn add_clip(&mut self, clip: Clip) -> Result<ClipId, ClipError> {
        let id = u32::try_from(self.clips.len()).map_err(|_| ClipError::TooManyClips)?;
        let (peak, _) = samples_peak_rms(clip.samples());
        if peak == 0.0 {
            log::warn!(
                "ClipBank: registered silent clip (id={id}, frames={})",
                clip.frames()
            );
        }
        self.clips.push(clip);
        Ok(ClipId(id))
    }

    /// Adds a named owned clip and returns its stable ID.
    ///
    /// Panics only if the bank exceeds `u32::MAX + 1` clips.
    pub fn add_named(&mut self, name: &str, clip: Clip) -> ClipId {
        let id = self.add_clip(clip).expect("ClipBank capacity exceeded");
        self.names.insert(name.to_owned(), id);
        id
    }

    /// Looks up a previously registered named clip ID without allocating.
    pub fn clip_id(&self, name: &str) -> Option<ClipId> {
        self.names.get(name).copied()
    }

    /// Returns `(peak_abs, rms)` amplitude for `id`, or `None` if `id` is out of range.
    pub fn clip_peak_rms(&self, id: ClipId) -> Option<(f32, f32)> {
        self.get(id).map(|clip| samples_peak_rms(clip.samples()))
    }

    /// Validates and adds interleaved stereo samples without an extra copy.
    pub fn add_samples(&mut self, samples: Box<[f32]>) -> Result<ClipId, ClipError> {
        self.add_clip(Clip::from_boxed(samples)?)
    }

    /// Returns a clip by ID, or `None` when the ID is not in this bank.
    pub fn get(&self, id: ClipId) -> Option<&Clip> {
        self.clips.get(id.0 as usize)
    }

    /// Returns the number of clips in the bank.
    pub fn len(&self) -> usize {
        self.clips.len()
    }

    /// Returns whether the bank contains no clips.
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// Freezes the bank for lock-free sharing with an audio callback.
    pub fn into_shared(self) -> Arc<Self> {
        Arc::new(self)
    }
}

fn samples_peak_rms(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &raw in samples {
        let s = if raw.is_finite() { raw } else { 0.0 };
        let abs = s.abs();
        if abs > peak {
            peak = abs;
        }
        sum_sq += f64::from(s) * f64::from(s);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    (peak, rms)
}

/// An error encountered while constructing a clip or clip bank.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipError {
    /// A clip must contain at least one stereo frame.
    Empty,
    /// Interleaved stereo data must contain an even number of samples.
    NotInterleavedStereo,
    /// The bank cannot contain more than `u32::MAX + 1` clips.
    TooManyClips,
    /// A clip is longer than [`MAX_CLIP_FRAMES`] (30 s at 48 kHz).
    TooLong,
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("audio clip is empty"),
            Self::NotInterleavedStereo => f.write_str("audio clip is not interleaved stereo data"),
            Self::TooManyClips => f.write_str("audio clip bank is full"),
            Self::TooLong => write!(
                f,
                "audio clip exceeds {MAX_CLIP_FRAMES} frames (30 s at {DEFAULT_SAMPLE_RATE} Hz)"
            ),
        }
    }
}

impl std::error::Error for ClipError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_interleaved_stereo_storage() {
        assert!(matches!(
            Clip::from_boxed(Box::new([])),
            Err(ClipError::Empty)
        ));
        assert!(matches!(
            Clip::from_boxed(Box::new([0.0])),
            Err(ClipError::NotInterleavedStereo)
        ));
        let clip = Clip::new([0.25, -0.25]).unwrap();
        assert_eq!(clip.frames(), 1);
        assert_eq!(clip.sample_rate(), DEFAULT_SAMPLE_RATE);
        assert_eq!(clip.samples(), &[0.25, -0.25]);
    }

    #[test]
    fn clips_longer_than_thirty_seconds_are_rejected() {
        // One frame past the cap, interleaved stereo.
        let oversized = vec![0.0; (MAX_CLIP_FRAMES + 1) * CHANNELS];
        assert!(matches!(
            Clip::from_boxed(oversized.into_boxed_slice()),
            Err(ClipError::TooLong)
        ));
        // Exactly at the cap is still valid.
        let exact = vec![0.0; MAX_CLIP_FRAMES * CHANNELS];
        let clip = Clip::from_boxed(exact.into_boxed_slice()).expect("cap is inclusive");
        assert_eq!(clip.frames(), MAX_CLIP_FRAMES);
        assert_eq!(MAX_CLIP_FRAMES, 1_440_000, "cap is 30 s at 48 kHz");
    }

    #[test]
    fn bank_ids_are_stable_and_lookup_is_checked() {
        let mut bank = ClipBank::new();
        assert!(bank.is_empty());
        let first = bank.add_samples(Box::new([0.0, 0.0])).unwrap();
        let second = bank.add_samples(Box::new([1.0, 1.0])).unwrap();
        assert_eq!(first, ClipId(0));
        assert_eq!(second, ClipId(1));
        assert_eq!(bank.len(), 2);
        assert!(bank.get(ClipId(2)).is_none());
        let shared = bank.into_shared();
        assert_eq!(shared.get(second).unwrap().samples(), &[1.0, 1.0]);
        assert_eq!(shared.clip_peak_rms(first), Some((0.0, 0.0)));
        assert_eq!(shared.clip_peak_rms(second), Some((1.0, 1.0)));
        assert_eq!(shared.clip_peak_rms(ClipId(99)), None);
    }

    #[test]
    fn named_clips_lookup_deterministically() {
        let mut bank = ClipBank::new();
        let jump = Clip::new([0.5, -0.5]).unwrap();
        let coin = Clip::new([0.25, 0.25]).unwrap();
        let jump_id = bank.add_named("jump", jump);
        let coin_id = bank.add_named("coin", coin);
        assert_eq!(bank.clip_id("jump"), Some(jump_id));
        assert_eq!(bank.clip_id("coin"), Some(coin_id));
        assert_eq!(bank.clip_id("missing"), None);
        let shared = bank.into_shared();
        assert_eq!(shared.clip_id("jump"), Some(jump_id));
        assert_eq!(shared.clip_id("coin"), Some(coin_id));
    }
}
