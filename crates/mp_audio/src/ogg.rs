//! Vorbis/OGG decoding through `lewton`, converted to engine stereo frames.
//!
//! Decoding is a game-thread operation: `lewton` allocates one `Vec<i16>` per
//! packet internally, which must never happen on the audio thread. Everything
//! returned here is plain 48 kHz interleaved stereo data the mixer can share
//! through an [`Arc`](std::sync::Arc).
//!
//! Sources that are mono are duplicated, sources with more than two channels
//! keep the first two, and any rate other than 48 kHz is linearly resampled.

use std::io::Cursor;

use lewton::inside_ogg::OggStreamReader;

use crate::resample::LinearResampler;
use crate::{Clip, ClipError, DEFAULT_SAMPLE_RATE, StereoFrame};

/// An OGG/Vorbis decode failure.
#[derive(Debug)]
pub enum OggError {
    /// The stream is not a decodable OGG/Vorbis file.
    Decode(String),
    /// The file produced no audio packets.
    Empty,
    /// The stream declares zero audio channels.
    NoChannels,
}

impl std::fmt::Display for OggError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(message) => write!(f, "could not decode OGG/Vorbis: {message}"),
            Self::Empty => f.write_str("OGG/Vorbis stream contains no audio"),
            Self::NoChannels => f.write_str("OGG/Vorbis stream declares no channels"),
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
    reader: OggStreamReader<Cursor<Vec<u8>>>,
    channels: usize,
    source_rate: u32,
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
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl VorbisReader {
    /// Opens an in-memory OGG/Vorbis file.
    pub fn new(bytes: Vec<u8>) -> Result<Self, OggError> {
        if bytes.is_empty() {
            return Err(OggError::Empty);
        }
        let reader = OggStreamReader::new(Cursor::new(bytes))
            .map_err(|error| OggError::Decode(error.to_string()))?;
        let channels = reader.ident_hdr.audio_channels as usize;
        if channels == 0 {
            return Err(OggError::NoChannels);
        }
        let source_rate = reader.ident_hdr.audio_sample_rate;
        let resampler =
            (source_rate != DEFAULT_SAMPLE_RATE).then(|| LinearResampler::new(source_rate));
        Ok(Self {
            reader,
            channels,
            source_rate,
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

    /// Whether the last [`read_packet`](Self::read_packet) hit end of stream.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Decodes the next packet and appends its 48 kHz frames to `out`.
    ///
    /// Returns the number of frames appended: `0` only at end of stream. An
    /// encoder may emit a priming packet that decodes to zero frames, so this
    /// keeps reading until it has samples or the stream ends. The packet buffer
    /// is reused, so a caller that reserves [`VorbisReader::max_packet_frames`]
    /// frames up front appends without reallocating after the first packet.
    pub fn read_packet(&mut self, out: &mut Vec<StereoFrame>) -> Result<usize, OggError> {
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
                    resampler.push(&self.packet, out);
                }
                None => out.extend_from_slice(&self.packet),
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
pub fn decode_ogg(bytes: &[u8]) -> Result<Vec<f32>, OggError> {
    let mut reader = VorbisReader::new(bytes.to_vec())?;
    let mut frames: Vec<StereoFrame> = Vec::with_capacity(1 << 15);
    while reader.read_packet(&mut frames)? > 0 {}
    if frames.is_empty() {
        return Err(OggError::Empty);
    }
    let mut samples = Vec::with_capacity(frames.len() * 2);
    for frame in frames {
        samples.push(frame.left);
        samples.push(frame.right);
    }
    Ok(samples)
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

    /// The committed fixture is a 0.5 s 440 Hz sine, encoded by ffmpeg.
    const TONE: &[u8] = include_bytes!("../tests/fixtures/tone.ogg");

    #[test]
    fn fixture_decodes_to_half_a_second_of_stereo() {
        let samples = decode_ogg(TONE).expect("tone.ogg decodes");
        let frames = samples.len() / 2;
        // ffmpeg and lewton both decode 23,552 frames: the first Vorbis
        // packet is a priming packet with no output.
        assert!(
            (23_400..=23_700).contains(&frames),
            "expected ~23.5k frames at 48 kHz, got {frames}"
        );
        let peak = samples.iter().fold(0.0_f32, |acc, s| acc.max(s.abs()));
        assert!(peak > 0.4, "tone should be loud, peak {peak}");
        // A mono source is duplicated, so both channels must match exactly.
        for pair in samples.as_chunks::<2>().0 {
            assert_eq!(pair[0], pair[1]);
        }
    }

    #[test]
    fn fixture_reports_its_source_format() {
        let reader = VorbisReader::new(TONE.to_vec()).expect("tone.ogg opens");
        assert_eq!(reader.source_rate(), 48_000);
        assert_eq!(reader.channels(), 2);
        assert!(!reader.is_finished());
    }

    #[test]
    fn empty_and_corrupt_inputs_are_reported() {
        assert!(matches!(decode_ogg(&[]), Err(OggError::Empty)));
        let garbage = vec![0x4f, 0x67, 0x67, 0x53, 0, 0, 0, 0];
        assert!(matches!(
            decode_ogg_clip(&garbage),
            Err(OggError::Decode(_))
        ));
    }

    #[test]
    fn reading_packets_concatenates_to_the_same_samples() {
        let expected = decode_ogg(TONE).unwrap();
        let mut reader = VorbisReader::new(TONE.to_vec()).unwrap();
        let mut frames = Vec::new();
        let mut packets = 0;
        loop {
            let written = reader.read_packet(&mut frames).unwrap();
            if written == 0 {
                break;
            }
            packets += 1;
            assert!(written <= VorbisReader::max_packet_frames());
        }
        assert!(packets >= 2, "a 0.5 s tone spans several packets");
        assert_eq!(frames.len() * 2, expected.len());
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame.left, expected[index * 2]);
            assert_eq!(frame.right, expected[index * 2 + 1]);
        }
        assert!(reader.is_finished());
    }
}
