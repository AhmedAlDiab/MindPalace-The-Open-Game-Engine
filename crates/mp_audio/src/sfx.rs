//! Deterministic procedural sound-effect presets baked to 48 kHz stereo clips.

use crate::synth::{
    Adsr, SynthNote, SynthVoiceState, Waveform, midi_to_hz, mix_seed, next_noise_sample,
};
use crate::{CHANNELS, Clip, DEFAULT_SAMPLE_RATE, MAX_CLIP_FRAMES, finite};

/// Built-in procedural SFX presets for `mp gen sfx` and runtime baking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SfxPreset {
    /// Chime variant.
    Chime,
    /// Click variant.
    Click,
    /// Fail variant.
    Fail,
    /// Impact variant.
    Impact,
    /// Ping variant.
    Ping,
    /// Pluck variant.
    Pluck,
    /// Pop variant.
    Pop,
    /// Slice variant.
    Slice,
    /// Win variant.
    Win,
}

impl SfxPreset {
    /// All constant.
    pub const ALL: [Self; 9] = [
        Self::Click,
        Self::Pop,
        Self::Chime,
        Self::Win,
        Self::Fail,
        Self::Slice,
        Self::Impact,
        Self::Ping,
        Self::Pluck,
    ];

    /// Name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Pop => "pop",
            Self::Chime => "chime",
            Self::Win => "win",
            Self::Fail => "fail",
            Self::Slice => "slice",
            Self::Impact => "impact",
            Self::Ping => "ping",
            Self::Pluck => "pluck",
        }
    }

    /// Parse.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "click" => Some(Self::Click),
            "pop" => Some(Self::Pop),
            "chime" => Some(Self::Chime),
            "win" => Some(Self::Win),
            "fail" => Some(Self::Fail),
            "slice" => Some(Self::Slice),
            "impact" => Some(Self::Impact),
            "ping" => Some(Self::Ping),
            "pluck" => Some(Self::Pluck),
            _ => None,
        }
    }
}

fn adsr(attack_s: f32, decay_s: f32, sustain: f32, release_s: f32) -> Adsr {
    Adsr {
        attack_s,
        decay_s,
        sustain,
        release_s,
    }
}

fn jitter(seed: u64, tag: u64, span: f32) -> f32 {
    let mut s = mix_seed(seed, tag);
    1.0 + next_noise_sample(&mut s) * span
}

fn mix_note(buf: &mut [f32], offset_frames: usize, note: SynthNote) {
    let mut v = SynthVoiceState::default();
    v.start(note, DEFAULT_SAMPLE_RATE);
    let total = buf.len() / CHANNELS;
    for i in offset_frames..total {
        if !v.is_active() {
            break;
        }
        let s = v.next_sample();
        let idx = i * CHANNELS;
        buf[idx] = finite(buf[idx] + s, 0.0).clamp(-1.0, 1.0);
        buf[idx + 1] = finite(buf[idx + 1] + s, 0.0).clamp(-1.0, 1.0);
    }
}

/// Deterministically synthesizes a 48 kHz interleaved-stereo [`Clip`] for `preset`.
pub fn bake_sfx_preset(preset: SfxPreset, seed: u64) -> Clip {
    let j = jitter(seed, 1, 0.06);
    let dur = match preset {
        SfxPreset::Click => 0.04,
        SfxPreset::Pop => 0.09,
        SfxPreset::Chime => 0.35,
        SfxPreset::Win => 0.55,
        SfxPreset::Fail => 0.48,
        SfxPreset::Slice => 0.16,
        SfxPreset::Impact => 0.24,
        SfxPreset::Ping => 0.28,
        SfxPreset::Pluck => 0.22,
    };
    let frames = ((dur * DEFAULT_SAMPLE_RATE as f32).round() as usize).clamp(1, MAX_CLIP_FRAMES);
    let mut buf = vec![0.0_f32; frames * CHANNELS];
    let (s1, s2) = (mix_seed(seed, 11), mix_seed(seed, 23));
    let sr = DEFAULT_SAMPLE_RATE as usize;

    match preset {
        SfxPreset::Click => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Square, 1400.0 * j, 0.025, 0.45)
                    .with_slide(520.0 * j)
                    .with_adsr(adsr(0.001, 0.015, 0.1, 0.008)),
            );
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Noise, 800.0, 0.012, 0.3)
                    .with_seed(s1)
                    .with_adsr(adsr(0.001, 0.008, 0.0, 0.003)),
            );
        }
        SfxPreset::Pop => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Sine, 240.0 * j, 0.085, 0.8)
                    .with_slide(760.0 * j)
                    .with_adsr(adsr(0.002, 0.04, 0.2, 0.03)),
            );
        }
        SfxPreset::Chime => {
            let env = adsr(0.004, 0.12, 0.25, 0.18);
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Sine, midi_to_hz(72) * j, 0.34, 0.55).with_adsr(env),
            );
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Triangle, midi_to_hz(79) * j, 0.34, 0.35).with_adsr(env),
            );
        }
        SfxPreset::Win => {
            let env = adsr(0.005, 0.08, 0.45, 0.12);
            for (i, midi) in [60u8, 64, 67, 72].into_iter().enumerate() {
                let n = SynthNote::new(Waveform::Triangle, midi_to_hz(midi) * j, 0.24, 0.55);
                mix_note(&mut buf, i * (sr / 11), n.with_adsr(env));
            }
        }
        SfxPreset::Fail => {
            let env = adsr(0.008, 0.09, 0.4, 0.12);
            for (i, midi) in [55u8, 52, 48].into_iter().enumerate() {
                let n = SynthNote::new(Waveform::Saw, midi_to_hz(midi) * j, 0.20, 0.35)
                    .with_slide(midi_to_hz(midi.saturating_sub(2)) * j);
                mix_note(&mut buf, i * (sr / 8), n.with_adsr(env));
            }
        }
        SfxPreset::Slice => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Noise, 1200.0, 0.15, 0.55)
                    .with_seed(s1)
                    .with_adsr(adsr(0.003, 0.06, 0.25, 0.07)),
            );
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Triangle, 1900.0 * j, 0.14, 0.3)
                    .with_slide(320.0 * j)
                    .with_adsr(adsr(0.002, 0.05, 0.1, 0.06)),
            );
        }
        SfxPreset::Impact => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Sine, 150.0 * j, 0.22, 0.85)
                    .with_slide(42.0 * j)
                    .with_adsr(adsr(0.002, 0.09, 0.15, 0.10)),
            );
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Noise, 300.0, 0.08, 0.4)
                    .with_seed(s2)
                    .with_adsr(adsr(0.001, 0.03, 0.0, 0.04)),
            );
        }
        SfxPreset::Ping => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Sine, 1046.5 * j, 0.27, 0.65)
                    .with_adsr(adsr(0.002, 0.10, 0.2, 0.14)),
            );
        }
        SfxPreset::Pluck => {
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Triangle, 392.0 * j, 0.21, 0.7)
                    .with_slide(370.0 * j)
                    .with_adsr(adsr(0.001, 0.07, 0.18, 0.11)),
            );
            mix_note(
                &mut buf,
                0,
                SynthNote::new(Waveform::Square, 784.0 * j, 0.06, 0.15)
                    .with_adsr(adsr(0.001, 0.025, 0.0, 0.02)),
            );
        }
    }
    Clip::from_boxed(buf.into_boxed_slice()).expect("valid SFX clip")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_wav, encode_wav_pcm16};

    #[test]
    fn all_nine_presets_are_finite_non_silent_deterministic_and_round_trip() {
        for preset in SfxPreset::ALL {
            assert_eq!(SfxPreset::parse(preset.name()), Some(preset));
            let a = bake_sfx_preset(preset, 42);
            let b = bake_sfx_preset(preset, 42);
            let c = bake_sfx_preset(preset, 99);
            assert_eq!(a.samples(), b.samples(), "{preset:?} deterministic");
            assert_ne!(a.samples(), c.samples(), "{preset:?} varies with seed");
            assert!(
                a.samples()
                    .iter()
                    .all(|s| s.is_finite() && (-1.0..=1.0).contains(s))
            );
            assert!(
                a.samples().iter().any(|s| s.abs() > 0.05),
                "{preset:?} non-silent"
            );
            let wav = encode_wav_pcm16(&a);
            let dec = decode_wav(&wav).expect("round-trip");
            assert_eq!(dec.frames(), a.frames());
        }
    }
}
