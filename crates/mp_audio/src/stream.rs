//! Lock-free streaming of decoded music into the audio callback.
//!
//! Long tracks are never fully decoded into a clip. Instead the game thread
//! pumps decoded frames through an [`rtrb`] ring and the audio callback pops
//! them, so memory stays flat no matter how long the music is.
//!
//! Two invariants matter here:
//!
//! * [`MusicStream::pump`] owns *all* decoding. It runs on the game thread.
//! * [`StreamSink`] never allocates, locks, or decodes. It only pops.
//!
//! A decoded Vorbis packet can carry up to 8,192 samples, far more than a
//! 64-frame callback budget. [`MusicStream`] therefore keeps the decoded packet
//! in a pre-allocated buffer plus a read cursor, so a full ring pauses mid-packet
//! and the next `pump` resumes from the exact same sample instead of dropping
//! the remainder.

use rtrb::{Consumer, Producer, PushError};

use crate::DEFAULT_SAMPLE_RATE;
use crate::StereoFrame;
use crate::ogg::{OggError, VorbisReader};

/// Frames a music ring holds: ~341 ms at 48 kHz.
pub const STREAM_RING_FRAMES: usize = 16_384;

/// The callback side of the music ring.
///
/// Owned by [`MixState`](crate::MixState). `next_frame` is a single `pop`, so it
/// is safe to call once per device frame from any real-time thread.
pub struct StreamSink {
    frames: Consumer<StereoFrame>,
    gain: f32,
    underruns: u64,
}

impl StreamSink {
    /// Wraps the receiving half of a stream ring.
    pub fn new(frames: Consumer<StereoFrame>, gain: f32) -> Self {
        Self {
            frames,
            gain: gain.clamp(0.0, 1.0),
            underruns: 0,
        }
    }

    /// Sets the stream gain, clamped to `0.0..=1.0`.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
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
        match self.frames.pop() {
            Ok(frame) => StereoFrame::new(frame.left * self.gain, frame.right * self.gain),
            Err(_) => {
                self.underruns = self.underruns.saturating_add(1);
                StereoFrame::SILENCE
            }
        }
    }

    /// Drops every frame still queued (stream stopped or restarted).
    pub fn clear(&mut self) {
        while self.frames.pop().is_ok() {}
    }

    /// Fills `out` from the ring, trailing frames silent. Returns frames popped.
    ///
    /// Allocation-free: the ring owns its storage and `out` is caller-provided.
    pub fn pull(&mut self, out: &mut [StereoFrame]) -> usize {
        let mut written = 0;
        for slot in out.iter_mut() {
            match self.frames.pop() {
                Ok(frame) => {
                    *slot = StereoFrame::new(frame.left * self.gain, frame.right * self.gain);
                    written += 1;
                }
                Err(_) => {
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

/// The game-thread side of a streaming decoder.
pub struct MusicStream {
    reader: VorbisReader,
    /// Decoded packet plus unread tail; reused for every packet.
    packet: Vec<StereoFrame>,
    /// Read cursor into [`Self::packet`]. Survives a full ring.
    src_pos: usize,
    feed: Producer<StereoFrame>,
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
    /// Opens an in-memory OGG/Vorbis track writing into `feed`.
    pub fn open_ogg(bytes: Vec<u8>, feed: Producer<StereoFrame>) -> Result<Self, OggError> {
        let reader = VorbisReader::new(bytes)?;
        // Resampling can expand a packet: a 44.1 kHz packet becomes ~1.09x its
        // source length at 48 kHz. Reserve that much so packet 1 never grows
        // the buffer.
        let scale = (DEFAULT_SAMPLE_RATE as f64 / f64::from(reader.source_rate().max(1))).ceil();
        let reserve = (scale as usize).max(1) * VorbisReader::max_packet_frames();
        Ok(Self {
            reader,
            packet: Vec::with_capacity(reserve),
            src_pos: 0,
            feed,
            finished: false,
            pushed: 0,
        })
    }

    /// Pushes at most `budget` frames into the ring.
    ///
    /// Refills the packet buffer only when the cursor reaches its end, so a
    /// partially consumed packet is always resumed exactly where it stopped.
    /// Returns the number of frames pushed (`0` means the ring is full or the
    /// track ended), and reports a decode error once.
    pub fn pump(&mut self, budget: usize) -> Result<usize, OggError> {
        let mut written = 0;
        while written < budget {
            if self.src_pos == self.packet.len() {
                if self.finished {
                    break;
                }
                self.packet.clear();
                self.src_pos = 0;
                if self.reader.read_packet(&mut self.packet)? == 0 {
                    self.finished = true;
                    break;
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
        self.pushed += written as u64;
        Ok(written)
    }

    /// Whether the decoder has reached end of stream.
    pub fn is_finished(&self) -> bool {
        self.finished && self.src_pos == self.packet.len()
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
        self.reader.source_rate()
    }

    /// Gives the writing half of the ring back so another stream can use it.
    pub fn into_feed(self) -> Producer<StereoFrame> {
        self.feed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ogg::decode_ogg;
    use rtrb::RingBuffer;

    const TONE: &[u8] = include_bytes!("../tests/fixtures/tone.ogg");

    fn pair(capacity: usize) -> (Producer<StereoFrame>, StreamSink) {
        let (producer, consumer) = RingBuffer::new(capacity);
        (producer, StreamSink::new(consumer, 1.0))
    }

    #[test]
    fn a_full_ring_resumes_mid_packet_without_dropping_samples() {
        let expected = decode_ogg(TONE).unwrap();
        let total_frames = expected.len() / 2;
        // A 64-frame ring with a 64-frame budget would lose the rest of every
        // packet without the cursor.
        let (producer, mut sink) = pair(64);
        let mut stream = MusicStream::open_ogg(TONE.to_vec(), producer).unwrap();

        let mut collected: Vec<StereoFrame> = Vec::with_capacity(total_frames);
        let mut scratch = [StereoFrame::SILENCE; 64];
        while collected.len() < total_frames {
            stream.pump(64).unwrap();
            let pulled = sink.pull(&mut scratch);
            collected.extend_from_slice(&scratch[..pulled]);
            // Simulate a callback that consumed exactly what the game pushed.
            if pulled == 0 && stream.is_finished() {
                break;
            }
        }
        assert_eq!(collected.len(), total_frames, "no sample may be dropped");
        for (index, frame) in collected.iter().enumerate() {
            assert_eq!(frame.left, expected[index * 2], "frame {index}");
            assert_eq!(frame.right, expected[index * 2 + 1], "frame {index}");
        }
        while stream.pump(64).unwrap() > 0 {}
        assert!(stream.is_finished());
    }

    #[test]
    fn oversized_budgets_stop_at_the_ring_capacity() {
        let (producer, _sink) = pair(128);
        let mut stream = MusicStream::open_ogg(TONE.to_vec(), producer).unwrap();
        assert_eq!(stream.pump(10_000).unwrap(), 128);
        assert_eq!(stream.free_slots(), 0);
        assert_eq!(stream.pump(10).unwrap(), 0, "ring is full");
        assert_eq!(stream.source_rate(), 48_000);
    }

    #[test]
    fn sink_reports_underruns_and_silence() {
        let (mut producer, mut sink) = pair(8);
        assert!(sink.buffered() == 0);
        assert_eq!(sink.next_frame(), StereoFrame::SILENCE);
        assert_eq!(sink.underruns(), 1);
        producer.push(StereoFrame::new(0.5, 0.25)).unwrap();
        assert_eq!(sink.buffered(), 1);
        assert_eq!(sink.next_frame(), StereoFrame::new(0.5, 0.25));
        sink.set_gain(0.5);
        producer.push(StereoFrame::new(0.5, 0.25)).unwrap();
        assert_eq!(sink.next_frame(), StereoFrame::new(0.25, 0.125));
    }

    #[test]
    fn pull_fills_trailing_frames_with_silence() {
        let (mut producer, mut sink) = pair(8);
        producer.push(StereoFrame::new(1.0, -1.0)).unwrap();
        let mut out = [StereoFrame::new(9.0, 9.0); 3];
        assert_eq!(sink.pull(&mut out), 1);
        assert_eq!(out[0], StereoFrame::new(1.0, -1.0));
        assert_eq!(out[1], StereoFrame::SILENCE);
        assert_eq!(out[2], StereoFrame::SILENCE);
        assert_eq!(sink.underruns(), 2);
    }
}
