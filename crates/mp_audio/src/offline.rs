//! Deterministic offline stereo mixer rendering and 64-bit FNV-1a audio hashing.
//!
//! Pure Rust, `wasm32`- and Android-NDK-safe, with zero external dependencies.

use std::sync::Arc;

use crate::mixer::AudioBus;
use crate::state::AudioCommand;
use crate::{ClipBank, DEFAULT_SAMPLE_RATE, Mixer, StereoFrame};

/// Audio frames rendered per 60 Hz simulation tick (`48_000 / 60`).
pub const AUDIO_FRAMES_PER_TICK: usize = (DEFAULT_SAMPLE_RATE / 60) as usize;

/// Hard ceiling on frames rendered during offline verification (10 seconds at 48 kHz).
pub const MAX_AUDIO_VERIFY_FRAMES: usize = (DEFAULT_SAMPLE_RATE as usize) * 10;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Summary produced by [`render_offline_hash`].
#[derive(Clone, Debug, PartialEq)]
pub struct OfflineAudioReport {
    /// 16 lowercase hex characters representing the 64-bit FNV-1a hash.
    pub audio_hash: String,
    /// Maximum absolute sample amplitude observed before final clamping.
    pub audio_peak: f32,
    /// True if any pre-clamp sample exceeded full scale (`|s| > 1.0`).
    pub audio_clipped: bool,
    /// Total stereo frames actually rendered.
    pub frames_rendered: usize,
}

#[inline]
fn canonical_f32_bits(sample: f32) -> [u8; 4] {
    let norm = if !sample.is_finite() || sample == 0.0 {
        0.0_f32
    } else {
        sample
    };
    norm.to_bits().to_le_bytes()
}

#[inline]
fn fnv_feed(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn apply_command(mixer: &mut Mixer, cmd: &AudioCommand) {
    match *cmd {
        AudioCommand::Play { clip, gain } => mixer.play(clip, gain, false),
        AudioCommand::PlayMusic {
            clip,
            gain,
            looping,
        } => mixer.play_on_bus(clip, AudioBus::Music, gain, 1.0, looping),
        AudioCommand::SetClipGain { clip, gain } => mixer.set_clip_gain(clip, gain),
        AudioCommand::StopClip { clip } => mixer.stop_clip(clip),
        AudioCommand::StopAll => mixer.stop_all(),
        AudioCommand::SetMasterGain { gain } => mixer.set_master_gain(gain),
        AudioCommand::PlayOnBus {
            clip,
            bus,
            gain,
            pitch,
            looping,
        } => mixer.play_on_bus(clip, bus, gain, pitch, looping),
        AudioCommand::SetBusGain { bus, gain } => mixer.set_bus_gain(bus, gain),
        AudioCommand::SetBusMuted { bus, muted } => mixer.set_bus_muted(bus, muted),
        AudioCommand::StopStream { .. } => {}
        AudioCommand::PlayAt {
            clip,
            bus,
            gain,
            pitch,
            looping,
            ..
        } => mixer.play_on_bus(clip, bus, gain, pitch, looping),
        AudioCommand::PlayNote { note, bus } => mixer.play_note(note, bus),
        AudioCommand::PlayNoteAt { note, bus, .. } => mixer.play_note(note, bus),
    }
}

#[derive(Clone, Copy)]
struct ScheduledCommand {
    at_frame: u64,
    cmd: AudioCommand,
}

/// Renders `total_frames` (clamped to [`MAX_AUDIO_VERIFY_FRAMES`]) offline at
/// [`DEFAULT_SAMPLE_RATE`] stereo using `commands` scheduled by `(tick, cmd)`.
///
/// The resulting hash is deterministic across runs and toolchains: `-0.0` is
/// normalized to `+0.0`, non-finite values to `0.0`, and bytes are fed in
/// little-endian IEEE-754 order.
pub fn render_offline_hash(
    bank: Arc<ClipBank>,
    commands: &[(u64, AudioCommand)],
    total_frames: usize,
) -> OfflineAudioReport {
    let frames = total_frames.clamp(1, MAX_AUDIO_VERIFY_FRAMES);
    let mut mixer = Mixer::new(DEFAULT_SAMPLE_RATE, bank);
    let mut cmd_idx = 0usize;
    let mut pending: Vec<ScheduledCommand> = Vec::with_capacity(commands.len());
    let mut peak = 0.0_f32;
    let mut hash = FNV_OFFSET;

    fnv_feed(&mut hash, &DEFAULT_SAMPLE_RATE.to_le_bytes());
    fnv_feed(&mut hash, &(frames as u64).to_le_bytes());

    for frame_idx in 0..frames {
        let tick = (frame_idx / AUDIO_FRAMES_PER_TICK) as u64;
        let cur_frame = frame_idx as u64;
        while cmd_idx < commands.len() && commands[cmd_idx].0 <= tick {
            let cmd = commands[cmd_idx].1;
            match cmd {
                AudioCommand::PlayAt { at_frame, .. }
                | AudioCommand::PlayNoteAt { at_frame, .. }
                    if at_frame > cur_frame =>
                {
                    pending.push(ScheduledCommand { at_frame, cmd });
                }
                _ => apply_command(&mut mixer, &cmd),
            }
            cmd_idx += 1;
        }
        let mut p_idx = 0usize;
        while p_idx < pending.len() {
            if pending[p_idx].at_frame <= cur_frame {
                let due = pending.swap_remove(p_idx);
                apply_command(&mut mixer, &due.cmd);
            } else {
                p_idx += 1;
            }
        }
        let frame = mixer.mix_frame_unclamped(StereoFrame::SILENCE);
        let lp = frame.left.abs();
        let rp = frame.right.abs();
        if lp.is_finite() && lp > peak {
            peak = lp;
        }
        if rp.is_finite() && rp > peak {
            peak = rp;
        }
        let clamped = frame.clamped();
        fnv_feed(&mut hash, &canonical_f32_bits(clamped.left));
        fnv_feed(&mut hash, &canonical_f32_bits(clamped.right));
    }

    let rounded_peak = (peak * 1_000_000.0).round() / 1_000_000.0;
    OfflineAudioReport {
        audio_hash: format!("{hash:016x}"),
        audio_peak: rounded_peak,
        audio_clipped: peak > 1.0,
        frames_rendered: frames,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClipBank;

    fn make_bank(samples: Vec<f32>) -> (Arc<ClipBank>, crate::ClipId) {
        let mut bank = ClipBank::new();
        let id = bank.add_samples(samples.into_boxed_slice()).unwrap();
        (bank.into_shared(), id)
    }

    #[test]
    fn identical_inputs_produce_identical_audio_hash() {
        let samples = vec![0.25_f32; 400 * 2];
        let (bank_a, clip_a) = make_bank(samples.clone());
        let (bank_b, clip_b) = make_bank(samples);
        let cmds_a = [(
            0,
            AudioCommand::Play {
                clip: clip_a,
                gain: 0.8,
            },
        )];
        let cmds_b = [(
            0,
            AudioCommand::Play {
                clip: clip_b,
                gain: 0.8,
            },
        )];
        let a = render_offline_hash(bank_a, &cmds_a, AUDIO_FRAMES_PER_TICK);
        let b = render_offline_hash(bank_b, &cmds_b, AUDIO_FRAMES_PER_TICK);
        assert_eq!(a.audio_hash.len(), 16);
        assert_eq!(a, b);
        assert!(!a.audio_clipped);
    }

    #[test]
    fn single_sample_change_moves_audio_hash() {
        let mut s1 = vec![0.25_f32; 400 * 2];
        let mut s2 = s1.clone();
        s2[200] = 0.2505;
        let (bank_a, clip_a) = make_bank(std::mem::take(&mut s1));
        let (bank_b, clip_b) = make_bank(s2);
        let a = render_offline_hash(
            bank_a,
            &[(
                0,
                AudioCommand::Play {
                    clip: clip_a,
                    gain: 0.8,
                },
            )],
            AUDIO_FRAMES_PER_TICK,
        );
        let b = render_offline_hash(
            bank_b,
            &[(
                0,
                AudioCommand::Play {
                    clip: clip_b,
                    gain: 0.8,
                },
            )],
            AUDIO_FRAMES_PER_TICK,
        );
        assert_ne!(a.audio_hash, b.audio_hash);
    }

    #[test]
    fn gain_pitch_and_clipping_are_detected() {
        let samples: Vec<f32> = (0..400)
            .flat_map(|i| {
                let v = (i as f32 * 0.05).sin();
                [v, v]
            })
            .collect();
        let (bank, clip) = make_bank(samples);
        let normal = render_offline_hash(
            Arc::clone(&bank),
            &[(
                0,
                AudioCommand::PlayOnBus {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 0.5,
                    pitch: 1.0,
                    looping: true,
                },
            )],
            AUDIO_FRAMES_PER_TICK,
        );
        let pitched = render_offline_hash(
            Arc::clone(&bank),
            &[(
                0,
                AudioCommand::PlayOnBus {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 0.5,
                    pitch: 1.5,
                    looping: true,
                },
            )],
            AUDIO_FRAMES_PER_TICK,
        );
        assert_ne!(normal.audio_hash, pitched.audio_hash);

        let (clip_bank, clip_id) = make_bank(vec![1.0_f32; 400 * 2]);
        let clipped = render_offline_hash(
            clip_bank,
            &[
                (0, AudioCommand::SetMasterGain { gain: 1.0 }),
                (
                    0,
                    AudioCommand::Play {
                        clip: clip_id,
                        gain: 1.0,
                    },
                ),
                (
                    0,
                    AudioCommand::Play {
                        clip: clip_id,
                        gain: 1.0,
                    },
                ),
            ],
            AUDIO_FRAMES_PER_TICK,
        );
        assert!(clipped.audio_clipped);
        assert!(clipped.audio_peak > 1.0);
    }

    #[test]
    fn delayed_play_at_differs_from_immediate_play() {
        let samples: Vec<f32> = (0..400)
            .flat_map(|i| {
                let v = (i as f32 * 0.08).sin();
                [v, v]
            })
            .collect();
        let (bank, clip) = make_bank(samples);
        let immediate = render_offline_hash(
            Arc::clone(&bank),
            &[(0, AudioCommand::Play { clip, gain: 0.7 })],
            AUDIO_FRAMES_PER_TICK,
        );
        let delayed = render_offline_hash(
            bank,
            &[(
                0,
                AudioCommand::PlayAt {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 0.7,
                    pitch: 1.0,
                    looping: false,
                    at_frame: 120,
                },
            )],
            AUDIO_FRAMES_PER_TICK,
        );
        assert_ne!(immediate.audio_hash, delayed.audio_hash);
    }
}
