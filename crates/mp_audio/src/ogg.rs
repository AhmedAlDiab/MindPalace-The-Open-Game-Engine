//! Vorbis/OGG decoding through `lewton`, converted to engine stereo frames.
//!
//! Decoding is a game-thread operation: `lewton` allocates one `Vec<i16>` per
//! packet internally, which must never happen on the audio thread. Everything
//! returned here is plain 48 kHz interleaved stereo data the mixer can share
//! through an [`Arc`].
//!
//! Sources that are mono are duplicated, sources with more than two channels
//! keep the first two, and any rate other than 48 kHz is linearly resampled.

use std::io::Cursor;
use std::sync::Arc;

use lewton::inside_ogg::OggStreamReader;

use crate::resample::LinearResampler;
use crate::{CHANNELS, Clip, ClipError, DEFAULT_SAMPLE_RATE, MAX_CLIP_FRAMES, StereoFrame};

const MIN_VORBIS_RATE: u32 = 8_000;
const MAX_VORBIS_RATE: u32 = 192_000;

fn clamp_vorbis_rate(rate: u32) -> u32 {
    rate.clamp(MIN_VORBIS_RATE, MAX_VORBIS_RATE)
}

/// An OGG/Vorbis decode failure.
#[derive(Debug)]
pub enum OggError {
    /// The stream is not a decodable OGG/Vorbis file.
    Decode(String),
    /// The file produced no audio packets.
    Empty,
    /// The stream declares zero audio channels.
    NoChannels,
    /// The stream is longer than [`MAX_CLIP_FRAMES`] (30 s at 48 kHz).
    TooLong,
}

impl std::fmt::Display for OggError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(message) => write!(f, "could not decode OGG/Vorbis: {message}"),
            Self::Empty => f.write_str("OGG/Vorbis stream contains no audio"),
            Self::NoChannels => f.write_str("OGG/Vorbis stream declares no channels"),
            Self::TooLong => write!(f, "OGG/Vorbis stream exceeds {MAX_CLIP_FRAMES} frames"),
        }
    }
}

impl std::error::Error for OggError {}

impl From<ClipError> for OggError {
    fn from(error: ClipError) -> Self {
        Self::Decode(error.to_string())
    }
}

/// An incremental Vorbis decoder producing [`StereoFrame`]s at 48 kHz.
///
/// One reader decodes one audio packet per [`read_packet`](Self::read_packet)
/// call, appending to a caller-owned buffer so streaming never grows a heap
/// allocation per packet beyond `lewton`'s own return value.
pub struct VorbisReader {
    bytes: Arc<[u8]>,
    reader: OggStreamReader<Cursor<Arc<[u8]>>>,
    channels: usize,
    source_rate: u32,
    output_rate: u32,
    resampler: Option<LinearResampler>,
    /// Scratch conversion of the current packet; reused across packets.
    packet: Vec<StereoFrame>,
    finished: bool,
}

impl std::fmt::Debug for VorbisReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VorbisReader")
            .field("channels", &self.channels)
            .field("source_rate", &self.source_rate)
            .field("output_rate", &self.output_rate)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl VorbisReader {
    /// Opens an in-memory OGG/Vorbis file targeting [`DEFAULT_SAMPLE_RATE`].
    pub fn new(bytes: Vec<u8>) -> Result<Self, OggError> {
        Self::with_output_rate(bytes, DEFAULT_SAMPLE_RATE)
    }

    /// Opens an in-memory OGG/Vorbis file resampling to `output_rate`.
    ///
    /// A zero `output_rate` falls back to [`DEFAULT_SAMPLE_RATE`].
    pub fn with_output_rate(bytes: Vec<u8>, output_rate: u32) -> Result<Self, OggError> {
        if bytes.is_empty() {
            return Err(OggError::Empty);
        }
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let reader = OggStreamReader::new(Cursor::new(Arc::clone(&bytes)))
            .map_err(|error| OggError::Decode(error.to_string()))?;
        let channels = reader.ident_hdr.audio_channels as usize;
        if channels == 0 {
            return Err(OggError::NoChannels);
        }
        let source_rate = clamp_vorbis_rate(reader.ident_hdr.audio_sample_rate);
        let output_rate = if output_rate == 0 {
            DEFAULT_SAMPLE_RATE
        } else {
            clamp_vorbis_rate(output_rate)
        };
        let resampler = (source_rate != output_rate)
            .then(|| LinearResampler::with_output_rate(source_rate, output_rate));
        Ok(Self {
            bytes,
            reader,
            channels,
            source_rate,
            output_rate,
            resampler,
            // A Vorbis packet is at most 8,192 samples; start there.
            packet: Vec::with_capacity(8_192),
            finished: false,
        })
    }

    /// Source channel count declared by the stream.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Source sample rate declared by the stream.
    pub fn source_rate(&self) -> u32 {
        self.source_rate
    }

    /// Output sample rate produced by this reader.
    pub fn output_rate(&self) -> u32 {
        self.output_rate
    }

    /// Whether the last [`read_packet`](Self::read_packet) hit end of stream.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Rewind the decoder cleanly back to frame 0 of the in-memory OGG stream.
    pub fn rewind(&mut self) -> Result<(), OggError> {
        let reader = OggStreamReader::new(Cursor::new(Arc::clone(&self.bytes)))
            .map_err(|error| OggError::Decode(error.to_string()))?;
        self.reader = reader;
        self.resampler = (self.source_rate != self.output_rate)
            .then(|| LinearResampler::with_output_rate(self.source_rate, self.output_rate));
        self.packet.clear();
        self.finished = false;
        Ok(())
    }

    /// Decodes the next packet and appends interleaved `left,right` samples.
    ///
    /// Same contract as [`read_packet`](Self::read_packet) but writes straight
    /// into the final `Vec<f32>`, so a straight 48 kHz stereo source needs no
    /// intermediate `Vec<StereoFrame>` copy. Returns the number of **frames**
    /// appended: `0` only at end of stream.
    pub fn read_packet_interleaved(&mut self, out: &mut Vec<f32>) -> Result<usize, OggError> {
        self.read_packet_interleaved_limited(out, usize::MAX)
    }

    fn read_packet_interleaved_limited(
        &mut self,
        out: &mut Vec<f32>,
        max_frames: usize,
    ) -> Result<usize, OggError> {
        if self.finished {
            return Ok(0);
        }
        loop {
            let Some(interleaved) = self
                .reader
                .read_dec_packet_itl()
                .map_err(|error| OggError::Decode(error.to_string()))?
            else {
                self.finished = true;
                return Ok(0);
            };
            let channels = self.channels;
            let before = out.len();
            let mut index = 0;
            while index + channels <= interleaved.len() {
                if (out.len() - before) / CHANNELS == max_frames {
                    return Err(OggError::TooLong);
                }
                let left = to_unit(interleaved[index]);
                let right = if channels == 1 {
                    left
                } else {
                    to_unit(interleaved[index + 1])
                };
                out.push(left);
                out.push(right);
                index += channels;
            }
            if out.len() == before {
                // Priming packet with no output; keep reading.
                continue;
            }
            return Ok((out.len() - before) / CHANNELS);
        }
    }

    /// Decodes the next packet and appends its 48 kHz frames to `out`.
    ///
    /// Returns the number of frames appended: `0` only at end of stream. An
    /// encoder may emit a priming packet that decodes to zero frames, so this
    /// keeps reading until it has samples or the stream ends. The packet buffer
    /// is reused, so a caller that reserves [`VorbisReader::max_packet_frames`]
    /// frames up front appends without reallocating after the first packet.
    pub fn read_packet(&mut self, out: &mut Vec<StereoFrame>) -> Result<usize, OggError> {
        self.read_packet_limited(out, usize::MAX)
    }

    pub(crate) fn read_packet_limited(
        &mut self,
        out: &mut Vec<StereoFrame>,
        max_frames: usize,
    ) -> Result<usize, OggError> {
        if self.finished {
            return Ok(0);
        }
        loop {
            let Some(interleaved) = self
                .reader
                .read_dec_packet_itl()
                .map_err(|error| OggError::Decode(error.to_string()))?
            else {
                self.finished = true;
                return Ok(0);
            };
            self.packet.clear();
            let channels = self.channels;
            let mut index = 0;
            while index + channels <= interleaved.len() {
                let frame = match channels {
                    1 => {
                        let mono = to_unit(interleaved[index]);
                        StereoFrame::new(mono, mono)
                    }
                    _ => StereoFrame::new(
                        to_unit(interleaved[index]),
                        to_unit(interleaved[index + 1]),
                    ),
                };
                self.packet.push(frame);
                index += channels;
            }
            if self.packet.is_empty() {
                // Priming packet with no output; keep reading.
                continue;
            }
            let before = out.len();
            match &mut self.resampler {
                Some(resampler) => {
                    resampler
                        .push_limited(&self.packet, out, max_frames)
                        .map_err(|_| OggError::TooLong)?;
                }
                None => {
                    if self.packet.len() > max_frames {
                        return Err(OggError::TooLong);
                    }
                    out.extend_from_slice(&self.packet);
                }
            }
            if out.len() == before && max_frames > 0 {
                // Resampling a short packet can defer every output frame; keep reading.
                continue;
            }
            return Ok(out.len() - before);
        }
    }

    /// Largest number of source frames one packet can carry.
    pub const fn max_packet_frames() -> usize {
        8_192
    }
}

/// Decode an entire OGG/Vorbis file into 48 kHz interleaved stereo `f32`.
///
/// A straight 48 kHz stereo source decodes directly into the returned buffer
/// (no transient `Vec<StereoFrame>` copy); anything that needs resampling falls
/// back to the frame path. Both paths stop at [`MAX_CLIP_FRAMES`] instead of
/// trusting the header's claimed length.
pub fn decode_ogg(bytes: &[u8]) -> Result<Vec<f32>, OggError> {
    let mut reader = VorbisReader::new(bytes.to_vec())?;
    let direct = reader.source_rate() == DEFAULT_SAMPLE_RATE;
    let mut samples: Vec<f32> = Vec::with_capacity(1 << 16);
    if direct {
        loop {
            let remaining = MAX_CLIP_FRAMES.saturating_sub(samples.len() / CHANNELS);
            if reader.read_packet_interleaved_limited(&mut samples, remaining)? == 0 {
                break;
            }
            check_length(&samples)?;
        }
    } else {
        let mut frames: Vec<StereoFrame> = Vec::with_capacity(1 << 15);
        loop {
            let remaining = MAX_CLIP_FRAMES.saturating_sub(frames.len());
            if reader.read_packet_limited(&mut frames, remaining)? == 0 {
                break;
            }
            check_length_frames(frames.len())?;
        }
        if frames.is_empty() {
            return Err(OggError::Empty);
        }
        samples = Vec::with_capacity(frames.len() * CHANNELS);
        for frame in frames {
            samples.push(frame.left);
            samples.push(frame.right);
        }
    }
    if samples.is_empty() {
        return Err(OggError::Empty);
    }
    Ok(samples)
}

/// Reject a buffer that already exceeds the clip cap.
fn check_length(samples: &[f32]) -> Result<(), OggError> {
    check_length_frames(samples.len() / CHANNELS)
}

/// Reject a frame count above the clip cap.
fn check_length_frames(frames: usize) -> Result<(), OggError> {
    if frames > MAX_CLIP_FRAMES {
        return Err(OggError::TooLong);
    }
    Ok(())
}

/// Decode an OGG/Vorbis file into a clip ready for the mixer.
pub fn decode_ogg_clip(bytes: &[u8]) -> Result<Clip, OggError> {
    Clip::from_boxed(decode_ogg(bytes)?.into_boxed_slice()).map_err(OggError::from)
}

/// Convert one `i16` sample to `-1.0..=1.0`.
#[inline]
fn to_unit(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_rates_are_bounded_to_audible_input_range() {
        assert_eq!(clamp_vorbis_rate(0), 8_000);
        assert_eq!(clamp_vorbis_rate(7_999), 8_000);
        assert_eq!(clamp_vorbis_rate(48_000), 48_000);
        assert_eq!(clamp_vorbis_rate(192_001), 192_000);
        assert_eq!(clamp_vorbis_rate(u32::MAX), 192_000);
    }

    #[test]
    fn resampled_packet_respects_caller_output_limit() {
        let mut reader =
            VorbisReader::new(include_bytes!("../tests/fixtures/tone.ogg").to_vec()).unwrap();
        let mut out = Vec::new();
        assert!(matches!(
            reader.read_packet_limited(&mut out, 1),
            Err(OggError::TooLong)
        ));
        assert!(out.len() <= 1);
    }

    #[test]
    fn downsampling_short_packets_never_signal_premature_eof() {
        let mut reader =
            VorbisReader::new(include_bytes!("../tests/fixtures/tone.ogg").to_vec()).unwrap();
        reader.resampler = Some(LinearResampler::new(192_000));
        let mut out = Vec::new();
        while reader.read_packet(&mut out).unwrap() > 0 {}
        assert!(reader.is_finished());
        let expected_src = decode_ogg(include_bytes!("../tests/fixtures/tone.ogg"))
            .unwrap()
            .len()
            / CHANNELS;
        let expected_min = expected_src / 4 - 2;
        assert!(out.len() >= expected_min, "got {} frames", out.len());
    }
}
