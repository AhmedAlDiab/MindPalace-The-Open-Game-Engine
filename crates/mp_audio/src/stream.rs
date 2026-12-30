//! Lock-free streaming of decoded music into the audio callback.
//!
//! [`MusicStream::pump`] decodes on the game thread and keeps unread packet
//! samples across full rings; [`StreamSink`] only pops without allocating.

use rtrb::{Consumer, PushError};

#[path = "stream_feed.rs"]
mod feed;
pub use feed::StreamFeed;

use crate::StereoFrame;
use crate::ogg::{OggError, VorbisReader};

/// Frames a music ring holds: ~341 ms at 48 kHz.
pub const STREAM_RING_FRAMES: usize = 16_384;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
/// The callback side of the music ring, owned by [`MixState`](crate::MixState).
/// A stop discards at most one ring of old samples before the next frame.
pub struct StreamSink {
    discard_through: Arc<AtomicU64>,
    discard_boundary: u64,
    consumed: u64,
    frames: Consumer<StereoFrame>,
    gain: f32,
    underruns: u64,
}

impl StreamSink {
    /// Wraps the receiving half of a stream ring.
    pub fn new(frames: Consumer<StereoFrame>, gain: f32) -> Self {
        Self::shared(frames, gain, Arc::new(AtomicU64::new(0)))
    }
    pub(crate) fn shared(
        frames: Consumer<StereoFrame>,
        gain: f32,
        discard_through: Arc<AtomicU64>,
    ) -> Self {
        Self {
            discard_through,
            discard_boundary: 0,
            consumed: 0,
            frames,
            gain: crate::finite(gain, 0.0).clamp(0.0, 1.0),
            underruns: 0,
        }
    }

    /// Sets the stream gain, clamped to `0.0..=1.0`.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = crate::finite(gain, 0.0).clamp(0.0, 1.0);
    }

    /// Current stream gain.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// Frames queued and not yet consumed.
    pub fn buffered(&self) -> usize {
        self.frames.slots()
    }

    /// Callbacks that found the ring empty.
    ///
    /// A steady non-zero count means the game thread is not pumping often
    /// enough; the music will stutter but never allocate or block.
    pub fn underruns(&self) -> u64 {
        self.underruns
    }

    /// Pops one frame, counting an underrun and returning silence when empty.
    #[inline]
    pub fn next_frame(&mut self) -> StereoFrame {
        self.snapshot_discard_boundary();
        self.next_frame_in_callback()
    }

    pub(crate) fn snapshot_discard_boundary(&mut self) {
        self.discard_boundary = self.discard_through.load(Ordering::Acquire);
    }

    #[inline]
    pub(crate) fn next_frame_in_callback(&mut self) -> StereoFrame {
        match self.pop_current() {
            Some(frame) => StereoFrame::new(
                crate::finite(crate::finite(frame.left, 0.0) * self.gain, 0.0),
                crate::finite(crate::finite(frame.right, 0.0) * self.gain, 0.0),
            ),
            None => {
                self.underruns = self.underruns.saturating_add(1);
                StereoFrame::SILENCE
            }
        }
    }

    /// Drops every frame still queued (stream stopped or restarted).
    pub fn clear(&mut self) {
        self.discard(self.consumed + self.frames.slots() as u64);
    }

    pub(crate) fn discard(&mut self, boundary: u64) {
        let count = boundary
            .saturating_sub(self.consumed)
            .min(self.frames.slots() as u64);
        for _ in 0..count {
            if self.frames.pop().is_err() {
                break;
            }
            self.consumed += 1;
        }
    }

    fn pop_current(&mut self) -> Option<StereoFrame> {
        if self.consumed < self.discard_boundary {
            self.discard(self.discard_boundary);
        }
        let frame = self.frames.pop().ok()?;
        self.consumed += 1;
        Some(frame)
    }

    /// Fills `out` from the ring, trailing frames silent. Returns frames popped.
    ///
    /// Allocation-free: the ring owns its storage and `out` is caller-provided.
    pub fn pull(&mut self, out: &mut [StereoFrame]) -> usize {
        self.snapshot_discard_boundary();
        let mut written = 0;
        for slot in out.iter_mut() {
            match self.pop_current() {
                Some(frame) => {
                    *slot = StereoFrame::new(
                        crate::finite(crate::finite(frame.left, 0.0) * self.gain, 0.0),
                        crate::finite(crate::finite(frame.right, 0.0) * self.gain, 0.0),
                    );
                    written += 1;
                }
                None => {
                    slot.left = 0.0;
                    slot.right = 0.0;
                }
            }
        }
        if written < out.len() {
            self.underruns = self.underruns.saturating_add((out.len() - written) as u64);
        }
        written
    }
}

enum StreamSource {
    Ogg(Box<VorbisReader>),
    Wav {
        frames: Vec<StereoFrame>,
        cursor: usize,
        source_rate: u32,
        output_rate: u32,
    },
}

/// The game-thread side of a streaming decoder.
pub struct MusicStream {
    source: StreamSource,
    /// Decoded packet plus unread tail; reused for every packet.
    packet: Vec<StereoFrame>,
    /// Read cursor into [`Self::packet`]. Survives a full ring.
    src_pos: usize,
    feed: StreamFeed,
    looping: bool,
    finished: bool,
    pushed: u64,
}

impl std::fmt::Debug for MusicStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MusicStream")
            .field("free_slots", &self.feed.slots())
            .field("pushed", &self.pushed)
            .field("finished", &self.finished)
            .field("resume_at", &self.src_pos)
            .finish_non_exhaustive()
    }
}

impl MusicStream {
    /// Opens an in-memory OGG/Vorbis or RIFF/WAVE track writing into `feed`.
    pub fn from_bytes(bytes: Vec<u8>, feed: impl Into<StreamFeed>) -> Result<Self, OggError> {
        Self::from_bytes_checked(bytes, feed.into()).map_err(|(error, _feed)| error)
    }

    /// Opens an in-memory OGG/Vorbis or RIFF/WAVE track using `feed.sample_rate()`.
    pub fn from_bytes_checked(
        bytes: Vec<u8>,
        feed: StreamFeed,
    ) -> Result<Self, (OggError, StreamFeed)> {
        let rate = feed.sample_rate();
        Self::from_bytes_checked_with_rate(bytes, feed, rate)
    }

    /// Opens an in-memory OGG/Vorbis or RIFF/WAVE track resampling to `output_rate`.
    pub fn from_bytes_checked_with_rate(
        bytes: Vec<u8>,
        feed: StreamFeed,
        output_rate: u32,
    ) -> Result<Self, (OggError, StreamFeed)> {
        if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
            let (frames, source_rate) = match crate::wav::decode_wav_with_rate(&bytes, output_rate)
            {
                Ok(decoded) => decoded,
                Err(err) => return Err((OggError::Decode(err.to_string()), feed)),
            };
            return Ok(Self {
                source: StreamSource::Wav {
                    frames,
                    cursor: 0,
                    source_rate,
                    output_rate: output_rate.max(1),
                },
                packet: Vec::new(),
                src_pos: 0,
                feed,
                looping: false,
                finished: false,
                pushed: 0,
            });
        }
        Self::open_ogg_checked_with_rate(bytes, feed, output_rate)
    }

    /// Opens an in-memory OGG/Vorbis track writing into `feed`.
    pub fn open_ogg(bytes: Vec<u8>, feed: impl Into<StreamFeed>) -> Result<Self, OggError> {
        Self::open_ogg_checked(bytes, feed.into()).map_err(|(error, _feed)| error)
    }

    /// Opens an in-memory OGG/Vorbis track resampling to `output_rate`.
    pub fn open_ogg_with_rate(
        bytes: Vec<u8>,
        feed: impl Into<StreamFeed>,
        output_rate: u32,
    ) -> Result<Self, OggError> {
        Self::open_ogg_checked_with_rate(bytes, feed.into(), output_rate)
            .map_err(|(error, _feed)| error)
    }

    /// Opens a track using `feed.sample_rate()`, returning `feed` on failure.
    pub fn open_ogg_checked(
        bytes: Vec<u8>,
        feed: StreamFeed,
    ) -> Result<Self, (OggError, StreamFeed)> {
        let rate = feed.sample_rate();
        Self::open_ogg_checked_with_rate(bytes, feed, rate)
    }

    /// Opens a track resampling to `output_rate`, returning `feed` on failure.
    pub fn open_ogg_checked_with_rate(
        bytes: Vec<u8>,
        feed: StreamFeed,
        output_rate: u32,
    ) -> Result<Self, (OggError, StreamFeed)> {
        let reader = match VorbisReader::with_output_rate(bytes, output_rate) {
            Ok(reader) => reader,
            Err(error) => return Err((error, feed)),
        };
        let scale =
            (f64::from(reader.output_rate()) / f64::from(reader.source_rate().max(1))).ceil();
        let reserve = (scale as usize).max(1) * VorbisReader::max_packet_frames();
        Ok(Self {
            source: StreamSource::Ogg(Box::new(reader)),
            packet: Vec::with_capacity(reserve),
            src_pos: 0,
            feed,
            looping: false,
            finished: false,
            pushed: 0,
        })
    }

    /// Enable or disable seamless looping back to the start of the track at EOF.
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    /// Return whether the stream loops back to the start at EOF.
    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// Pushes at most `budget` frames into the ring without dropping mid-packet samples.
    pub fn pump(&mut self, budget: usize) -> Result<usize, OggError> {
        let mut written = 0;
        while written < budget {
            match &mut self.source {
                StreamSource::Wav { frames, cursor, .. } => {
                    if *cursor >= frames.len() {
                        if self.looping && !frames.is_empty() {
                            *cursor = 0;
                            self.finished = false;
                        } else {
                            self.finished = true;
                            break;
                        }
                    }
                    match self.feed.push(frames[*cursor]) {
                        Ok(()) => {
                            *cursor += 1;
                            written += 1;
                        }
                        Err(PushError::Full(_)) => break,
                    }
                }
                StreamSource::Ogg(reader) => {
                    if self.src_pos == self.packet.len() {
                        if self.finished {
                            break;
                        }
                        self.packet.clear();
                        self.src_pos = 0;
                        if reader.read_packet_limited(&mut self.packet, crate::MAX_CLIP_FRAMES)?
                            == 0
                        {
                            if self.looping && reader.rewind().is_ok() {
                                if reader
                                    .read_packet_limited(&mut self.packet, crate::MAX_CLIP_FRAMES)?
                                    == 0
                                {
                                    self.finished = true;
                                    break;
                                }
                            } else {
                                self.finished = true;
                                break;
                            }
                        }
                    }
                    match self.feed.push(self.packet[self.src_pos]) {
                        Ok(()) => {
                            self.src_pos += 1;
                            written += 1;
                        }
                        // Ring full: keep the cursor and resume on the next call.
                        Err(PushError::Full(_)) => break,
                    }
                }
            }
        }
        self.pushed += written as u64;
        Ok(written)
    }

    /// Seek deterministically to `seconds` from the start of the track.
    ///
    /// Returns `false` if `seconds` is non-finite or the underlying stream cannot
    /// be rewound. Negative values clamp to `0.0`; values past EOF position at EOF.
    pub fn seek_seconds(&mut self, seconds: f32) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let clamped = f64::from(seconds.max(0.0));
        match &mut self.source {
            StreamSource::Wav {
                frames,
                cursor,
                output_rate,
                ..
            } => {
                let target = (clamped * f64::from(*output_rate)).round() as usize;
                let next = target.min(frames.len());
                *cursor = next;
                self.finished = next >= frames.len();
                true
            }
            StreamSource::Ogg(reader) => {
                let target_frames = (clamped * f64::from(reader.output_rate())).round() as u64;
                if reader.rewind().is_err() {
                    return false;
                }
                self.packet.clear();
                self.src_pos = 0;
                self.finished = false;
                let mut skipped = 0u64;
                while skipped < target_frames {
                    self.packet.clear();
                    let decoded = match reader
                        .read_packet_limited(&mut self.packet, crate::MAX_CLIP_FRAMES)
                    {
                        Ok(n) => n as u64,
                        Err(_) => {
                            self.finished = true;
                            return false;
                        }
                    };
                    if decoded == 0 {
                        self.finished = true;
                        self.src_pos = self.packet.len();
                        return true;
                    }
                    if skipped + decoded > target_frames {
                        self.src_pos = (target_frames - skipped) as usize;
                        return true;
                    }
                    skipped += decoded;
                }
                self.packet.clear();
                self.src_pos = 0;
                true
            }
        }
    }

    /// Whether the decoder has reached end of stream.
    pub fn is_finished(&self) -> bool {
        match &self.source {
            StreamSource::Wav { frames, cursor, .. } => self.finished && *cursor >= frames.len(),
            StreamSource::Ogg(_) => self.finished && self.src_pos == self.packet.len(),
        }
    }

    /// Total frames handed to the ring since opening.
    pub fn pushed_frames(&self) -> u64 {
        self.pushed
    }

    /// Frames the caller still has room to push.
    pub fn free_slots(&self) -> usize {
        self.feed.slots()
    }

    /// Source sample rate declared by the track.
    pub fn source_rate(&self) -> u32 {
        match &self.source {
            StreamSource::Ogg(reader) => reader.source_rate(),
            StreamSource::Wav { source_rate, .. } => *source_rate,
        }
    }

    /// Output sample rate produced by this stream.
    pub fn output_rate(&self) -> u32 {
        match &self.source {
            StreamSource::Ogg(reader) => reader.output_rate(),
            StreamSource::Wav { output_rate, .. } => *output_rate,
        }
    }

    /// Gives the writing half of the ring back so another stream can use it.
    pub fn into_feed(self) -> StreamFeed {
        self.feed
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
