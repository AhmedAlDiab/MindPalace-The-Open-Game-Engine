//! Audio replies report command acceptance, not clip existence or audibility.
//! Hosts must install a handle (an empty bank suffices for synthesized notes).

use mp_audio::{AudioBus, ClipId, SynthNote, Waveform};

use super::args::{exact_id, scoped, strict_f32, strict_finite_f64, unit_channel};
use super::stack::Stack;

fn bus(stack: &Stack, index: i32) -> Option<AudioBus> {
    if stack.omitted(index) {
        return Some(AudioBus::Sfx);
    }
    match stack.string(index)? {
        "sfx" => Some(AudioBus::Sfx),
        "music" => Some(AudioBus::Music),
        _ => None,
    }
}

fn bounded(stack: &Stack, index: i32, min: f64, max: f64) -> Option<f32> {
    let n = strict_finite_f64(stack.number(index)?)?;
    if !(min..=max).contains(&n) {
        return None;
    }
    Some(n as f32)
}

fn sfx_args(stack: &Stack) -> Option<(ClipId, AudioBus, f32, f32)> {
    match stack.arity() {
        1 | 2 => {
            // Match mlua's legacy numeric-string conversion and truncating
            // float-to-u32 cast, rejecting overflow rather than saturating.
            let clip = stack.legacy_number(1)?.trunc();
            if !(0.0..=u32::MAX as f64).contains(&clip) {
                return None;
            }
            let gain = if stack.omitted(2) {
                1.0
            } else {
                stack.legacy_number(2)? as f32
            };
            if !gain.is_finite() {
                return None;
            }
            Some((
                ClipId(clip as u32),
                AudioBus::Sfx,
                gain.clamp(0.0, 2.0),
                1.0,
            ))
        }
        3 | 4 => {
            let clip = ClipId(u32::try_from(exact_id(stack.number(1)?)?.0).ok()?);
            let gain = if stack.omitted(2) {
                1.0
            } else {
                strict_f32(stack.number(2)?)?.clamp(0.0, 2.0)
            };
            let pitch = if stack.omitted(3) {
                1.0
            } else {
                bounded(stack, 3, 0.25, 4.0)?
            };
            Some((clip, bus(stack, 4)?, gain, pitch))
        }
        _ => None,
    }
}

pub(super) fn play_sfx(stack: &Stack) -> mlua::Result<bool> {
    scoped(
        || sfx_args(stack),
        |app, (clip, bus, gain, pitch)| {
            app.record_audio_command(mp_audio::AudioCommand::PlayOnBus {
                clip,
                bus,
                gain,
                pitch,
                looping: false,
            });
            app.audio_mut()
                .is_some_and(|audio| audio.play_on_bus(clip, bus, gain, pitch, false).is_ok())
        },
    )
}

pub(super) fn play_note(stack: &Stack) -> mlua::Result<bool> {
    scoped(
        || {
            if !(3..=5).contains(&stack.arity()) {
                return None;
            }
            let wave = match stack.string(1)? {
                "sine" => Waveform::Sine,
                "square" => Waveform::Square,
                "triangle" => Waveform::Triangle,
                "saw" => Waveform::Saw,
                "noise" => Waveform::Noise,
                _ => return None,
            };
            let hz = bounded(stack, 2, 20.0, 20_000.0)?;
            let seconds = bounded(stack, 3, 0.001, 30.0)?;
            let gain = if stack.omitted(4) {
                1.0
            } else {
                unit_channel(stack.number(4)?)?
            };
            Some((SynthNote::new(wave, hz, seconds, gain), bus(stack, 5)?))
        },
        |app, (note, bus)| {
            app.record_audio_command(mp_audio::AudioCommand::PlayNote { note, bus });
            app.audio_mut()
                .is_some_and(|audio| audio.play_note(note, bus).is_ok())
        },
    )
}
