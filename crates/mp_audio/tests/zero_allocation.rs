//! Integration guard for the callback's no-heap-allocation contract.

mod support;

use mp_audio::{
    AudioBus, AudioCommand, COMMAND_CAPACITY, ClipBank, ComboLadderConfig, ComboPitchLadder,
    DEFAULT_SAMPLE_RATE, MixState, SpatialAudioConfig, SynthNote, Waveform, compute_spatial_2d,
    compute_spatial_3d,
};
use rtrb::RingBuffer;
use std::sync::Arc;
use support::ALLOCATIONS;

#[test]
fn one_hundred_callbacks_do_not_allocate() {
    let mut bank = ClipBank::new();
    let clip = bank
        .add_samples(
            (0..DEFAULT_SAMPLE_RATE as usize * 2)
                .map(|index| if index % 2 == 0 { 0.5 } else { -0.5 })
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        )
        .unwrap();
    let (mut producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
    let mut state = MixState::new(consumer, Arc::new(bank), DEFAULT_SAMPLE_RATE);
    producer
        .push(AudioCommand::PlayMusic {
            clip,
            gain: 0.8,
            looping: true,
        })
        .unwrap();

    // Warm lazy CPU/library paths before taking the measurement. All buffers
    // used by the measured callbacks have fixed stack storage.
    let mut output = [0.0_f32; 256];
    let mut ladder = ComboPitchLadder::new(ComboLadderConfig::default());
    let note_tpl = SynthNote::new(Waveform::Triangle, 330.0, 0.08, 0.3);
    state.process_interleaved(&mut output);
    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();

    let spatial_cfg = SpatialAudioConfig::default();
    for callback in 0..100 {
        let _ = compute_spatial_2d([0.0, 0.0], [callback as f32 * 0.1, 1.0], 1.0, &spatial_cfg);
        let _ = compute_spatial_3d(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [callback as f32 * 0.1, 0.0, 2.0],
            1.0,
            &spatial_cfg,
        );
        if let Some(note) = ladder.trigger_note(
            callback as f64 * 0.05,
            state.mixer().active_voices(),
            note_tpl,
        ) {
            let _ = producer.push(AudioCommand::PlayNote {
                note,
                bus: AudioBus::Sfx,
            });
        }
        if callback % 10 == 0 {
            producer
                .push(AudioCommand::SetClipGain {
                    clip,
                    gain: 0.25 + callback as f32 * 0.005,
                })
                .unwrap();
            // M7: pitched bus voices + bus gain/mute ramps in the same loop.
            producer
                .push(AudioCommand::PlayOnBus {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 0.5,
                    pitch: 1.0 + (callback % 5) as f32 * 0.1,
                    looping: false,
                })
                .unwrap();
            producer
                .push(AudioCommand::PlayNote {
                    note: SynthNote::new(
                        Waveform::Triangle,
                        330.0 + callback as f32 * 4.0,
                        0.08,
                        0.3,
                    ),
                    bus: AudioBus::Sfx,
                })
                .unwrap();
            if callback % 25 == 0 {
                producer
                    .push(AudioCommand::PlayNoteAt {
                        note: SynthNote::new(Waveform::Noise, 440.0, 0.03, 0.2),
                        bus: AudioBus::Sfx,
                        at_frame: state.clock().frames_rendered() + 64,
                    })
                    .unwrap();
            }
            if callback % 20 == 0 {
                producer
                    .push(AudioCommand::SetBusGain {
                        bus: AudioBus::Music,
                        gain: 0.9,
                    })
                    .unwrap();
            }
            if callback == 50 {
                producer
                    .push(AudioCommand::SetBusMuted {
                        bus: AudioBus::Music,
                        muted: true,
                    })
                    .unwrap();
            }
            if callback == 70 {
                producer
                    .push(AudioCommand::SetBusMuted {
                        bus: AudioBus::Music,
                        muted: false,
                    })
                    .unwrap();
            }
        }
        state.process_interleaved(&mut output);
    }

    let after = ALLOCATIONS.get();
    assert_eq!(after, before, "audio callbacks allocated on the heap");
    assert!(output.iter().any(|sample| *sample != 0.0));
}
