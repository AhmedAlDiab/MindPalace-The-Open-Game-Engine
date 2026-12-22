//! Integration guard for the streaming music path.
//!
//! The M9 music stream splits work in two: [`MusicStream::pump`] decodes on the
//! game thread and may allocate (inside `lewton`), while everything the audio
//! callback touches must not. This suite measures the callback half only:
//! `MixState::process_interleaved` with a [`StreamSink`] attached, a
//! [`AudioClock`] counting frames, and scheduled plays firing mid-buffer.
//!
//! The test drives the callback inline, so the test thread's counter covers
//! the stop command, mixing, clock reads and final direct pulls.

mod support;

use mp_audio::{
    AudioBus, AudioClock, AudioCommand, COMMAND_CAPACITY, ClipBank, DEFAULT_SAMPLE_RATE, MixState,
    STREAM_RING_FRAMES, StereoFrame, StreamSink,
};
use rtrb::RingBuffer;
use std::sync::Arc;
use support::ALLOCATIONS;

fn bank_with_clip() -> (Arc<ClipBank>, mp_audio::ClipId) {
    let mut bank = ClipBank::new();
    let clip = bank
        .add_samples(vec![0.4_f32; 4_800].into_boxed_slice())
        .unwrap();
    (Arc::new(bank), clip)
}

#[test]
fn streamed_audio_callbacks_do_not_allocate() {
    let (bank, clip) = bank_with_clip();
    let (mut commands, consumer) = RingBuffer::new(COMMAND_CAPACITY);
    let (mut feed, sink) = RingBuffer::new(STREAM_RING_FRAMES);
    let clock = Arc::new(AudioClock::new(DEFAULT_SAMPLE_RATE));
    let mut state = MixState::with_clock(consumer, bank, DEFAULT_SAMPLE_RATE, Arc::clone(&clock));
    state.attach_stream(StreamSink::new(sink, 1.0));

    // Pre-fill the streamed ring: the callback half never decodes.
    for index in 0..8_192 {
        let value = if index % 2 == 0 { 0.2 } else { -0.2 };
        feed.push(StereoFrame::new(value, value)).unwrap();
    }

    // Warm lazy CPU/library paths: the first callback drains commands and
    // starts a scheduled play through the mixer's voice scan.
    let mut output = [0.0_f32; 512];
    commands
        .push(AudioCommand::PlayAt {
            clip,
            bus: AudioBus::Music,
            gain: 0.5,
            pitch: 1.0,
            looping: false,
            at_frame: 0,
        })
        .unwrap();
    state.process_interleaved(&mut output);
    state.process_interleaved(&mut output);
    let mut scratch = [StereoFrame::SILENCE; 64];
    for frame in &mut scratch {
        *frame = state.next_frame();
    }

    // Schedule plays that land *inside* the measured window, so `start_due`
    // and `Mixer::play_on_bus` are part of the measurement.
    let base = state.clock().frames_rendered();
    for offset in [128_u64, 256, 384, 512] {
        commands
            .push(AudioCommand::PlayAt {
                clip,
                bus: AudioBus::Sfx,
                gain: 0.3,
                pitch: 1.0,
                looping: false,
                at_frame: base + offset,
            })
            .unwrap();
    }

    ALLOCATIONS.with(|_| {});
    let before = ALLOCATIONS.get();
    // The previous track ends ahead of the 576 warmed/consumed frames. Its tail
    // must be discarded inside the measured callback without allocation.
    commands
        .push(AudioCommand::StopStream {
            discard_through: 1_024,
        })
        .unwrap();
    let buffered_before_discard = state.stream_sink().unwrap().buffered();
    state.process_commands();
    assert_eq!(
        state.stream_sink().unwrap().buffered(),
        buffered_before_discard - (1_024 - 576),
        "the measured path must discard exactly the old tail"
    );
    let mut heard_music = false;
    for callback in 0..12 {
        if callback % 8 == 0 {
            commands
                .push(AudioCommand::SetBusGain {
                    bus: AudioBus::Music,
                    gain: 0.6 + callback as f32 * 0.002,
                })
                .unwrap();
        }
        state.process_interleaved(&mut output);
        heard_music |= output.iter().any(|sample| *sample != 0.0);
    }
    // Clock reads and direct sink pulls use the same measured window.
    for _ in 0..16 {
        let underruns = state.stream_sink().map(StreamSink::underruns).unwrap_or(0);
        assert!(underruns == 0, "the ring should stay ahead");
        clock.on_frames_rendered(64);
        let _ = clock.audible_time_us();
        let _ = clock.audible_frames();
    }
    for _ in 0..4 {
        for frame in &mut scratch {
            *frame = state.next_frame();
        }
    }
    let after = ALLOCATIONS.get();

    assert_eq!(after, before, "streamed audio callbacks allocated");
    assert!(state.clock().frames_rendered() >= base + 12 * 256);
    assert!(heard_music, "the streamed ring should reach the output");
    assert!(scratch.iter().any(|frame| frame.left != 0.0));
}
