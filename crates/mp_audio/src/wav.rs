//! Dependency-free WAV decoding: PCM16 and IEEE-float32, mono or stereo,
//! resampled to the engine's fixed 48 kHz interleaved-stereo `Clip`.
//!
//! Decoding happens on the game thread at load time from any
//! `AssetSource`, so desktop and Android load identical files with no
//! host-crate footprint.

use crate::{CHANNELS, Clip, ClipBank, ClipError, ClipId, DEFAULT_SAMPLE_RATE, MAX_CLIP_FRAMES};

/// Why a WAV file could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WavError {
    /// Missing `RIFF`/`WAVE` magic.
    NotRiff,
    /// Audio format neither PCM (1) nor IEEE float (3).
    UnsupportedFormat(u16),
    /// Bits per sample other than 16 (PCM) or 32 (float).
    UnsupportedBits(u16),
    /// Channel count other than 1 or 2.
    UnsupportedChannels(u16),
    /// File ends inside a chunk header or the data chunk.
    Truncated,
    /// No `data` chunk, or it decodes to zero frames.
    Empty,
    /// Sample rate is zero.
    InvalidRate,
    /// The decoded clip failed validation (see `ClipError`).
    Clip(ClipError),
}

impl std::fmt::Display for WavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRiff => f.write_str("not a RIFF/WAVE file"),
            Self::UnsupportedFormat(fmt) => write!(f, "unsupported WAV format {fmt}"),
            Self::UnsupportedBits(bits) => write!(f, "unsupported WAV bit depth {bits}"),
            Self::UnsupportedChannels(ch) => write!(f, "unsupported WAV channels {ch}"),
            Self::Truncated => f.write_str("WAV file is truncated"),
            Self::Empty => f.write_str("WAV file has no audio frames"),
            Self::InvalidRate => f.write_str("WAV sample rate is zero"),
            Self::Clip(error) => write!(f, "decoded clip invalid: {error}"),
        }
    }
}

impl std::error::Error for WavError {}

impl From<ClipError> for WavError {
    fn from(error: ClipError) -> Self {
        Self::Clip(error)
    }
}

fn u16le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Decode one WAV file into a 48 kHz interleaved-stereo [`Clip`].
pub fn decode_wav(bytes: &[u8]) -> Result<Clip, WavError> {
    let (frames, _source_rate) = decode_wav_with_rate(bytes, DEFAULT_SAMPLE_RATE)?;
    let mut samples = Vec::with_capacity(frames.len() * CHANNELS);
    for frame in frames {
        samples.push(frame.left);
        samples.push(frame.right);
    }
    Clip::from_boxed(samples.into_boxed_slice()).map_err(WavError::from)
}

/// Decode one WAV file into stereo frames resampled to `output_rate`, returning `(frames, source_rate)`.
pub(crate) fn decode_wav_with_rate(
    bytes: &[u8],
    output_rate: u32,
) -> Result<(Vec<crate::StereoFrame>, u32), WavError> {
    let output_rate = output_rate.max(1);
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotRiff);
    }
    let (mut format, mut channels, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
    let mut data = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32le(bytes, pos + 4) as usize;
        let body_start = pos + 8;
        let body = bytes[body_start..].get(..size);
        if id == b"data" {
            // Check the declared duration even if only the header is available.
            data = Some((body, size));
            if body.is_none() {
                break;
            }
        } else {
            let body = body.ok_or(WavError::Truncated)?;
            if id == b"fmt " {
                if body.len() < 16 {
                    return Err(WavError::Truncated);
                }
                format = u16le(body, 0);
                channels = u16le(body, 2);
                rate = u32le(body, 4);
                bits = u16le(body, 14);
            }
        }
        pos = body_start
            .checked_add(size)
            .and_then(|end| end.checked_add(size & 1))
            .ok_or(WavError::Truncated)?; // chunks are word-aligned
    }
    let (data, data_len) = data.ok_or(WavError::Empty)?;
    if rate == 0 {
        return Err(WavError::InvalidRate);
    }
    if channels != 1 && channels != 2 {
        return Err(WavError::UnsupportedChannels(channels));
    }
    let frame_bytes = match format {
        1 if bits == 16 => 2usize,
        3 if bits == 32 => 4usize,
        1 | 3 => return Err(WavError::UnsupportedBits(bits)),
        other => return Err(WavError::UnsupportedFormat(other)),
    };
    let src_frames = data_len / (frame_bytes * channels as usize);
    if src_frames == 0 {
        return Err(WavError::Empty);
    }
    // A RIFF chunk length fits in u32, but its resampled frame count need not
    // fit in usize on a 32-bit host. Check the cap before narrowing or allocating.
    let out_frames = src_frames as u64 * u64::from(output_rate) / u64::from(rate);
    if out_frames > MAX_CLIP_FRAMES as u64 {
        return Err(WavError::Clip(ClipError::TooLong));
    }
    let out_frames = (out_frames as usize).max(1);
    let data = data.ok_or(WavError::Truncated)?;
    let sample = |frame: usize, channel: usize| -> f32 {
        let at = (frame * channels as usize + channel) * frame_bytes;
        if format == 1 {
            f32::from(i16::from_le_bytes([data[at], data[at + 1]])) / 32768.0
        } else {
            crate::finite(
                f32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]),
                0.0,
            )
        }
    };
    let mut frames = Vec::with_capacity(out_frames);
    for out in 0..out_frames {
        let src_pos = out as f64 * rate as f64 / output_rate as f64;
        let lo = (src_pos as usize).min(src_frames - 1);
        let hi = (lo + 1).min(src_frames - 1);
        let frac = (src_pos - lo as f64) as f32;
        let interp = |channel: usize| {
            let src_ch = if channels == 1 { 0 } else { channel };
            let a = sample(lo, src_ch);
            let b = sample(hi, src_ch);
            if frac == 0.0 {
                a
            } else {
                crate::finite(a * (1.0 - frac) + b * frac, 0.0)
            }
        };
        frames.push(crate::StereoFrame::new(interp(0), interp(1)));
    }
    Ok((frames, rate))
}

impl ClipBank {
    /// Decode `bytes` as WAV and add the clip, returning its stable ID.
    pub fn add_wav(&mut self, bytes: &[u8]) -> Result<ClipId, WavError> {
        let clip = decode_wav(bytes)?;
        self.add_clip(clip).map_err(WavError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
    }

    struct CountingAllocator;

    // SAFETY: forwards the original pointer and layout contracts to System.
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let _ = ALLOCATIONS.try_with(|count| {
                if let Some(n) = count.get() {
                    count.set(Some(n + 1));
                }
            });
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    fn wav_header(format: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&36u32.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&format.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        let byte_rate = rate * u32::from(channels) * u32::from(bits) / 8;
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn pcm16_mono_upsamples_to_48khz_stereo() {
        let mut data = Vec::new();
        for v in [0i16, 16384, -16384, 32767] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let clip = decode_wav(&wav_header(1, 1, 24_000, 16, &data)).unwrap();
        assert_eq!(clip.frames(), 8, "4 frames at 24kHz -> 8 at 48kHz");
        assert_eq!(clip.samples()[0], 0.0);
        assert_eq!(clip.samples()[1], 0.0, "mono duplicated to both channels");
        // Frame 1 = source frame 0.5 = midway 0 -> 16384 (0.5): L at index 2.
        assert!((clip.samples()[2] - 0.25).abs() < 0.01);
        assert!((clip.samples()[4] - 0.5).abs() < 0.001);
    }

    #[test]
    fn float_wav_nonfinite_samples_do_not_poison_interpolation() {
        let data: Vec<_> = [f32::NAN, 0.5, f32::INFINITY]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let clip = decode_wav(&wav_header(3, 1, 24000, 32, &data)).unwrap();
        assert_eq!(&clip.samples()[..6], &[0., 0., 0.25, 0.25, 0.5, 0.5]);
        assert!(clip.samples().iter().all(|x| x.is_finite()));
    }
    #[test]
    fn float_wav_extreme_finite_samples_never_produce_nan_or_inf() {
        let data: Vec<_> = [f32::MAX, -f32::MAX, -f32::MAX, f32::MAX]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let clip = decode_wav(&wav_header(3, 1, 24_000, 32, &data)).unwrap();
        assert_eq!(clip.frames(), 8);
        assert!(clip.samples().iter().all(|s| s.is_finite()));
    }

    #[test]
    fn float32_stereo_passes_through_at_native_rate() {
        let mut data = Vec::new();
        for v in [0.5f32, -0.5f32, 0.25f32, -0.25f32] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let clip = decode_wav(&wav_header(3, 2, 48_000, 32, &data)).unwrap();
        assert_eq!(clip.frames(), 2);
        assert_eq!(clip.samples(), &[0.5, -0.5, 0.25, -0.25]);
    }

    #[test]
    fn rejects_bad_magic_bits_and_truncation() {
        assert!(matches!(decode_wav(b"NOPE"), Err(WavError::NotRiff)));
        assert!(matches!(
            decode_wav(&wav_header(1, 1, 48_000, 8, &[0u8; 8])),
            Err(WavError::UnsupportedBits(8))
        ));
        let mut truncated = wav_header(1, 1, 48_000, 16, &[0u8; 16]);
        truncated.truncate(20);
        assert!(matches!(decode_wav(&truncated), Err(WavError::Truncated)));
    }

    #[test]
    fn rejects_sixty_second_wav_before_allocating() {
        // Sixty mono PCM16 frames at 1 Hz would expand to 60 s of 48 kHz stereo.
        let bytes = wav_header(1, 1, 1, 16, &[0; 120]);
        for input in [&bytes[..44], &bytes] {
            ALLOCATIONS.set(Some(0));
            let result = decode_wav(input);
            let allocations = ALLOCATIONS.replace(None);
            assert!(matches!(result, Err(WavError::Clip(ClipError::TooLong))));
            assert_eq!(allocations, Some(0));
        }
    }

    #[test]
    fn bank_add_wav_assigns_stable_id() {
        let mut bank = ClipBank::new();
        let mut data = Vec::new();
        data.extend_from_slice(&1000i16.to_le_bytes());
        let id = bank.add_wav(&wav_header(1, 1, 48_000, 16, &data)).unwrap();
        assert_eq!(id, ClipId(0));
        assert_eq!(bank.get(id).unwrap().frames(), 1);
    }
}
