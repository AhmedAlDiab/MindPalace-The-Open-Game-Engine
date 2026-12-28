//! Tests for procedural synth voices, scales, chords, AudioClock sync, and stealing.

use mp_audio::{
    Adsr, AudioBus, AudioCommand, AudioHandle, COMMAND_CAPACITY, Chord, ClipBank,
    DEFAULT_SAMPLE_RATE, GAIN_RAMP_FRAMES, MAX_CLIP_FRAMES, MAX_VOICES, MixState, Mixer, Scale,
    StereoFrame, SynthNote, Waveform, bake_synth_clip, chord_midi, midi_to_hz, scale_midi,
};
use rtrb::RingBuffer;

#[test]
fn midi_scales_and_chords_are_exact() {
    assert!((midi_to_hz(69) - 440.0).abs() < 0.01);
    assert!((midi_to_hz(81) - 880.0).abs() < 0.05);
    assert!((midi_to_hz(57) - 220.0).abs() < 0.02);
    assert_eq!(scale_midi(60, Scale::Major, 2), 64);
    assert_eq!(scale_midi(60, Scale::Major, 7), 72);
    assert_eq!(scale_midi(60, Scale::PentatonicMinor, 1), 63);
    let mut out = [0u8; 4];
    assert_eq!(chord_midi(60, Chord::Major, &mut out), 3);
    assert_eq!(&out[..3], &[60, 64, 67]);
    assert_eq!(chord_midi(60, Chord::Seventh, &mut out), 4);
    assert_eq!(out, [60, 64, 67, 70]);
}

#[test]
fn all_waveforms_and_adsr_stay_finite_and_clamped() {
    for wf in [
        Waveform::Sine,
        Waveform::Square,
        Waveform::Triangle,
        Waveform::Saw,
        Waveform::Noise,
    ] {
        let clip = bake_synth_clip(SynthNote::new(wf, 440.0, 0.05, 0.8).with_adsr(Adsr {
            attack_s: 0.005,
            decay_s: 0.01,
            sustain: 0.5,
            release_s: 0.01,
        }));
        assert!(clip.frames() > 100);
        assert!(
            clip.samples()
                .iter()
                .all(|s| s.is_finite() && (-1.0..=1.0).contains(s))
        );
        assert!(clip.samples().iter().any(|s| s.abs() > 0.1));
    }
}

#[test]
fn sanitizes_nan_inf_negative_and_caps_at_max_clip_frames() {
    let dirty = SynthNote::new(Waveform::Sine, f32::NAN, f32::INFINITY, 9.0)
        .with_slide(-50.0)
        .with_adsr(Adsr {
            attack_s: -1.0,
            decay_s: f32::NAN,
            sustain: 2.0,
            release_s: f32::INFINITY,
        });
    let s = dirty.sanitized();
    assert!(s.freq_hz.is_finite() && s.end_freq_hz >= 20.0);
    assert_eq!(s.gain, 1.0);
    assert_eq!(s.adsr.attack_s, 0.0);
    assert_eq!(s.adsr.sustain, 1.0);

    let clip = bake_synth_clip(SynthNote::new(Waveform::Sine, 440.0, 120.0, 0.5));
    assert_eq!(clip.frames(), MAX_CLIP_FRAMES);
}

#[test]
fn synth_honors_bus_gain_mute_and_audio_clock_scheduling() {
    let bank = ClipBank::new().into_shared();
    let (mut prod, cons) = RingBuffer::new(COMMAND_CAPACITY);
    let mut state = MixState::new(cons, bank, DEFAULT_SAMPLE_RATE);
    state.mixer_mut().set_master_gain(1.0);
    let note = SynthNote::new(Waveform::Square, 440.0, 0.2, 0.8);
    prod.push(AudioCommand::PlayNoteAt {
        note,
        bus: AudioBus::Sfx,
        at_frame: 256,
    })
    .unwrap();
    let mut buf = [StereoFrame::SILENCE; 256];
    state.process(&mut buf);
    assert!(buf.iter().all(|f| f.left == 0.0), "silent before at_frame");
    state.process(&mut buf);
    assert!(
        buf.iter().any(|f| f.left.abs() > 0.1),
        "audible at/after at_frame"
    );

    // Muting SFX bus ramps synth output to silence.
    state.mixer_mut().set_bus_muted(AudioBus::Sfx, true);
    state.process(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES + 2]);
    let mut muted = [StereoFrame::SILENCE; 64];
    state.process(&mut muted);
    assert!(muted.iter().all(|f| f.left == 0.0));
}

#[test]
fn voice_stealing_protects_looping_music_from_synth_bursts() {
    let mut bank = ClipBank::new();
    let bed = bank
        .add_samples(vec![0.02; 4800].into_boxed_slice())
        .unwrap();
    let mut mixer = Mixer::new(DEFAULT_SAMPLE_RATE, bank.into_shared());
    mixer.set_master_gain(1.0);
    for _ in 0..(MAX_VOICES - 1) {
        mixer.play_on_bus(bed, AudioBus::Music, 1.0, 1.0, true);
    }
    // Occupy the final slot with a long synth note on Sfx.
    mixer.play_note(
        SynthNote::new(Waveform::Sine, 440.0, 10.0, 0.5),
        AudioBus::Sfx,
    );
    assert_eq!(mixer.active_voices(), MAX_VOICES);
    mixer.mix(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES + 4]);

    // A burst of short synth notes must steal the synth slot, never a looping music voice.
    for _ in 0..4 {
        mixer.play_note(
            SynthNote::new(Waveform::Sine, 880.0, 0.005, 0.5),
            AudioBus::Sfx,
        );
    }
    assert_eq!(mixer.active_voices(), MAX_VOICES);

    // Wait longer than the 5 ms short note (but far shorter than the 10 s evicted note).
    mixer.mix(&mut [StereoFrame::SILENCE; 400]);
    assert_eq!(
        mixer.active_voices(),
        MAX_VOICES - 1,
        "short synth note must have stolen the long synth slot while all looping music voices survived"
    );

    // Mute Sfx and confirm every single looping Music voice is still sounding at full level.
    mixer.set_bus_muted(AudioBus::Sfx, true);
    mixer.mix(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES + 2]);
    let expected = (MAX_VOICES - 1) as f32 * 0.02;
    let frame = mixer.next_frame();
    assert!(
        (frame.left - expected).abs() < 1e-4,
        "expected {expected} from {} surviving music voices, got {}",
        MAX_VOICES - 1,
        frame.left
    );
}

#[test]
fn audio_handle_schedules_synth_notes_on_null_backend() {
    let mut audio = AudioHandle::null(ClipBank::new().into_shared());
    let note = SynthNote::new(Waveform::Triangle, 523.25, 0.1, 0.7);
    audio.play_note(note, AudioBus::Sfx).unwrap();
    audio.play_note_at_frame(note, AudioBus::Sfx, 100).unwrap();
    let mut out = [0.0f32; 512];
    assert!(audio.render_null(&mut out));
    assert!(out.iter().any(|s| s.abs() > 0.05));
}

#[test]
fn short_note_with_long_release_ramps_smoothly_from_zero() {
    let note = SynthNote::new(Waveform::Square, 440.0, 0.02, 0.8).with_adsr(Adsr {
        attack_s: 0.005,
        decay_s: 0.05,
        sustain: 0.6,
        release_s: 0.05,
    });
    let clip = bake_synth_clip(note);
    let data = clip.samples();
    let first = data[0];
    assert!(
        first.abs() < 1e-4,
        "sample 0 should start at 0.0 without a click, got {first}"
    );
    let last = data[data.len() - 2];
    assert!(
        last.abs() < 0.05,
        "final sample should decay smoothly near 0.0, got {last}"
    );
    let max_amp = data.iter().copied().map(f32::abs).fold(0.0f32, f32::max);
    assert!(
        max_amp > 0.5,
        "short note should still reach audible peak: {max_amp}"
    );
}

#[test]
fn thirty_two_full_scale_voices_saturate_without_poison() {
    for (sample, expected) in [
        (1.0_f32, StereoFrame::new(1.0, 1.0)),
        (-1.0_f32, StereoFrame::new(-1.0, -1.0)),
    ] {
        let mut bank = ClipBank::new();
        let clip = bank
            .add_samples(vec![sample; 128].into_boxed_slice())
            .unwrap();
        let mut mixer = Mixer::new(DEFAULT_SAMPLE_RATE, bank.into_shared());
        mixer.set_master_gain(1.0);
        for _ in 0..MAX_VOICES + 4 {
            mixer.play(clip, 1.0, true);
        }
        assert_eq!(mixer.active_voices(), MAX_VOICES);
        mixer.mix(&mut [StereoFrame::SILENCE; GAIN_RAMP_FRAMES + 1]);
        let frame = mixer.next_frame();
        assert_eq!(frame, expected);
        assert!(frame.left.is_finite() && frame.right.is_finite());
        assert_eq!(mixer.next_frame(), expected);
        assert_eq!(mixer.next_frame(), expected);
    }
}

#[test]
fn non_finite_source_samples_cannot_poison_other_voices() {
    let mut bank = ClipBank::new();
    let mut dirty = [0.0_f32; 64];
    for (i, s) in dirty.iter_mut().enumerate() {
        *s = match i % 3 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            _ => f32::NEG_INFINITY,
        };
    }
    let poison = bank.add_samples(dirty.to_vec().into_boxed_slice()).unwrap();
    let clean = bank
        .add_samples(vec![0.5_f32; 64].into_boxed_slice())
        .unwrap();
    let mut mixer = Mixer::new(DEFAULT_SAMPLE_RATE, bank.into_shared());
    mixer.set_master_gain(1.0);
    mixer.play(poison, 1.0, true);
    mixer.play(clean, 1.0, true);
    assert_eq!(mixer.active_voices(), 2);
    let frames: Vec<StereoFrame> = (0..GAIN_RAMP_FRAMES + 1 + 128)
        .map(|_| mixer.next_frame())
        .collect();
    assert!(frames.iter().all(|f| {
        f.left.is_finite()
            && f.right.is_finite()
            && (-1.0..=1.0).contains(&f.left)
            && (-1.0..=1.0).contains(&f.right)
    }));
    assert!(frames.iter().any(|f| f.left > 0.0 && f.right > 0.0));
}

#[test]
fn tone_sweep_and_noise_burst_are_deterministic_bounded_and_audible() {
    let env = mp_audio::AdsrEnvelope::new(0.005, 0.02, 0.5, 0.03);
    let sweep_a = mp_audio::tone_sweep(220.0, 880.0, 0.1, Waveform::Sine, env, 0.8);
    let sweep_b = mp_audio::tone_sweep(220.0, 880.0, 0.1, Waveform::Sine, env, 0.8);
    assert_eq!(sweep_a.samples().len(), 4_800 * 2);
    assert_eq!(sweep_a.samples(), sweep_b.samples());
    assert!(
        sweep_a
            .samples()
            .iter()
            .all(|s| s.is_finite() && (-1.0..=1.0).contains(s))
    );
    assert!(sweep_a.samples().iter().any(|s| s.abs() > 0.1));

    let noise_a = mp_audio::noise_burst(0xC0FF_EE42, 0.05, env, 0.6);
    let noise_b = mp_audio::noise_burst(0xC0FF_EE42, 0.05, env, 0.6);
    let noise_c = mp_audio::noise_burst(0xDEAD_BEEF, 0.05, env, 0.6);
    assert_eq!(noise_a.samples().len(), 2_400 * 2);
    assert_eq!(noise_a.samples(), noise_b.samples());
    assert_ne!(noise_a.samples(), noise_c.samples());
    assert!(
        noise_a
            .samples()
            .iter()
            .all(|s| s.is_finite() && (-1.0..=1.0).contains(s))
    );
    assert!(noise_a.samples().iter().any(|s| s.abs() > 0.05));
    assert!(env.gain_at_48k(0, 4_800) <= env.gain_at_48k(240, 4_800));
    assert_eq!(env.gain_at_48k(4_800, 4_800), 0.0);
}
