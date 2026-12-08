//! Deterministic procedural sound effects for the shared `mp_audio::ClipBank`.
//!
//! Samples are interleaved stereo `[-1, 1]` floats at 48 kHz. Generation runs
//! once during host setup; gameplay only sends fixed-size play commands.

use std::f32::consts::TAU;

/// PCM sample rate shared with `mp_audio`.
pub const SAMPLE_RATE: u32 = 48_000;
/// Interleaved left/right channel count.
pub const CHANNELS: u16 = 2;

/// Procedural effects in `ClipBank` insertion order (numeric IDs 0 through 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    Shot,
    Impact,
    Explosion,
    Pulse,
    GameOver,
}

impl Clip {
    pub const fn frames(self) -> usize {
        let millis = match self {
            Self::Shot => 85,
            Self::Impact => 120,
            Self::Explosion => 360,
            Self::Pulse => 520,
            Self::GameOver => 650,
        };
        SAMPLE_RATE as usize * millis / 1_000
    }
}

/// Generate a deterministic stereo PCM clip with a short anti-click fade.
pub fn generate(clip: Clip) -> Box<[f32]> {
    let frames = clip.frames();
    let mut samples = vec![0.0_f32; frames * CHANNELS as usize];
    let mut noise = 0x51_7a_11_c3_u32;
    for frame in 0..frames {
        let t = frame as f32 / SAMPLE_RATE as f32;
        let progress = frame as f32 / frames as f32;
        let envelope = (1.0 - progress).powi(2) * (frame.min(48) as f32 / 48.0);
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let random = (noise >> 8) as f32 / 8_388_607.5 - 1.0;
        let mono = match clip {
            Clip::Shot => {
                let phase = TAU * (920.0 * t - 1_800.0 * t * t);
                (phase.sin() * 0.55 + random * 0.12) * envelope
            }
            Clip::Impact => (random * 0.5 + (TAU * 145.0 * t).sin() * 0.35) * envelope,
            Clip::Explosion => {
                let rumble = (TAU * (72.0 * t - 24.0 * t * t)).sin();
                (random * 0.62 + rumble * 0.32) * envelope
            }
            Clip::Pulse => {
                let sweep = TAU * (110.0 * t + 820.0 * t * t);
                (sweep.sin() * 0.42 + (sweep * 0.5).sin() * 0.2) * envelope
            }
            Clip::GameOver => {
                let note = if progress < 0.33 {
                    330.0
                } else if progress < 0.66 {
                    247.0
                } else {
                    165.0
                };
                (TAU * note * t).sin() * 0.5 * envelope
            }
        };
        // Very subtle fixed stereo width, with no sample-format conversion.
        samples[frame * 2] = (mono * 0.96).clamp(-1.0, 1.0);
        samples[frame * 2 + 1] = mono.clamp(-1.0, 1.0);
    }
    samples.into_boxed_slice()
}
