//! Self-contained PCM16 RIFF/WAVE encoder matching [`crate::decode_wav`].

use crate::{CHANNELS, Clip, DEFAULT_SAMPLE_RATE, finite};

/// Encodes a 48 kHz interleaved-stereo [`Clip`] as a 16-bit PCM RIFF/WAVE byte buffer.
/// Non-finite samples become silence; amplitudes are clamped to `[-1.0, 1.0]`.
pub fn encode_wav_pcm16(clip: &Clip) -> Vec<u8> {
    let samples = clip.samples();
    let sample_count = samples.len();
    let data_bytes = (sample_count * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = DEFAULT_SAMPLE_RATE * CHANNELS as u32 * 2;
    let block_align = (CHANNELS * 2) as u16;

    let mut out = Vec::with_capacity(44 + sample_count * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&(CHANNELS as u16).to_le_bytes());
    out.extend_from_slice(&DEFAULT_SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for &s in samples {
        let clamped = finite(s, 0.0).clamp(-1.0, 1.0);
        let q = (clamped * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode_wav;

    #[test]
    fn pcm16_encoder_round_trips_through_decode_wav() {
        let clip = Clip::new([0.0, 0.0, 0.5, -0.5, f32::NAN, 2.0, -2.0, 0.25]).unwrap();
        let wav = encode_wav_pcm16(&clip);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 8 * 2);
        let decoded = decode_wav(&wav).expect("decode round-trip");
        assert_eq!(decoded.frames(), clip.frames());
        assert!((decoded.samples()[2] - 0.5).abs() < 0.001);
        assert!((decoded.samples()[3] + 0.5).abs() < 0.001);
        assert_eq!(decoded.samples()[4], 0.0, "NaN sanitized to silence");
        assert!(
            (decoded.samples()[5] - 1.0).abs() < 0.001,
            "+2 clamped to +1"
        );
        assert!(
            (decoded.samples()[6] + 1.0).abs() < 0.001,
            "-2 clamped to -1"
        );
    }
}
