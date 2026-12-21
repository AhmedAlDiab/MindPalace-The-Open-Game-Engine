use super::*;
use crate::{MixState, StreamSink};
use rtrb::RingBuffer;

#[test]
fn nonfinite_voice_gain_and_pitch_are_sanitized() {
    let mut voice = Voice::default();
    voice.start(
        ClipId(0),
        48000,
        f32::NAN,
        true,
        AudioBus::Music,
        f32::INFINITY,
    );
    assert_eq!((voice.pitch, voice.gain.target), (1., 0.));
}
#[test]
fn nonfinite_bus_master_and_stream_gains_recover() {
    let mut m = Mixer::new(48000, ClipBank::new().into_shared());
    let (_, rx) = RingBuffer::new(1);
    let mut sink = StreamSink::new(rx, f32::NAN);
    for (input, want) in [(f32::NAN, 0.), (f32::INFINITY, 0.), (1., 1.)] {
        m.set_master_gain(input);
        m.set_bus_gain(AudioBus::Music, input);
        sink.set_gain(input);
        assert_eq!(
            (m.master_gain(), m.bus_gain(AudioBus::Music), sink.gain()),
            (want, want, want)
        );
    }
}
#[test]
fn gain_ramp_recovers_poisoned_state_and_converges() {
    let mut r = GainRamp {
        current: f32::NAN,
        target: f32::INFINITY,
        step: f32::NAN,
        remaining: 3,
    };
    assert_eq!(r.next(), 0.);
    r.set(0.7);
    for _ in 0..GAIN_RAMP_FRAMES {
        assert!(r.next().is_finite());
    }
    assert_eq!(r.next(), 0.7);
}
#[test]
fn stereo_frame_nonfinite_channels_become_silence() {
    assert_eq!(
        StereoFrame::new(f32::NAN, f32::NEG_INFINITY).clamped(),
        StereoFrame::SILENCE
    );
}
#[test]
fn music_stream_respects_master_gain_ducking_and_music_bus_mute() {
    let (mut tx, rx) = RingBuffer::new(256);
    for _ in 0..256 {
        tx.push(StereoFrame::new(1., 1.)).unwrap();
    }
    let (mut cmd, commands) = RingBuffer::new(2);
    let mut state = MixState::new(commands, ClipBank::new().into_shared(), 48000);
    state.attach_stream(StreamSink::new(rx, 1.));
    for (command, want) in [
        (crate::AudioCommand::SetMasterGain { gain: 0.2 }, 0.2),
        (
            crate::AudioCommand::SetBusMuted {
                bus: AudioBus::Music,
                muted: true,
            },
            0.,
        ),
    ] {
        cmd.push(command).unwrap();
        state.process_commands();
        for _ in 0..GAIN_RAMP_FRAMES {
            state.next_frame();
        }
        assert_eq!(state.next_frame().left, want);
    }
}
#[test]
fn voice_steal_prefers_higher_normalized_progress() {
    let mut bank = ClipBank::new();
    let long = bank.add_samples(vec![0.; 2000].into_boxed_slice()).unwrap();
    let short = bank.add_samples(vec![0.; 200].into_boxed_slice()).unwrap();
    let mut m = Mixer::new(48000, bank.into_shared());
    for _ in 1..MAX_VOICES {
        m.play(long, 1., false);
    }
    m.play(short, 1., false);
    if let VoiceSource::Clip { position, .. } = &mut m.voices[0].source {
        *position = 300.;
    }
    if let VoiceSource::Clip { position, .. } = &mut m.voices[MAX_VOICES - 1].source {
        *position = 90.;
    }
    m.play(long, 1., false);
    assert!(matches!(
        m.voices[MAX_VOICES - 1].source,
        VoiceSource::Clip { clip, .. } if clip == long
    ));
}
