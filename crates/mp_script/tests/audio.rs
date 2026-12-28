//! Scoped command acceptance and device-independent null mixer checks.

use mp_audio::{
    AudioBus, AudioHandle, COMMAND_CAPACITY, ClipBank, ClipId, MAX_VOICES, SynthNote, Waveform,
};
use mp_runtime::GameApp;
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn app() -> GameApp {
    let scene =
        serde_json::from_str(r#"{"name":"audio","canvas":{"width":320,"height":240}}"#).unwrap();
    GameApp::from_scene(scene, 42).unwrap()
}

fn eval(app: &mut GameApp, source: &str) {
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    with_app_scope(app, || vm.eval_chunk("audio.luau", source)).unwrap();
}

fn render(audio: &mut AudioHandle) -> [f32; 1024] {
    let mut out = [f32::NAN; 1024];
    assert!(audio.render_null(&mut out));
    assert!(out.iter().all(|sample| sample.is_finite()));
    out
}

#[test]
fn absent_handle_rejects_both_verbs() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        assert(mp.play_sfx(0) == false)
        assert(mp.play_sfx(0, nil, 1, 'music') == false)
        assert(mp.play_note('sine', 440, 1) == false)
        "#,
    );
    assert!(app.audio_mut().is_none());
}

#[test]
fn clip_defaults_coercions_clamps_and_pitch_match_native_playback() {
    let mut app = app();
    let mut bank = ClipBank::new();
    let clip = bank.add_samples(Box::new([0.25; 256])).unwrap();
    assert_eq!(clip, ClipId(0));
    let bank = bank.into_shared();
    let mut expected = AudioHandle::null(bank.clone());
    app.set_audio(AudioHandle::null(bank));
    for audio in [&mut expected, app.audio_mut().unwrap()] {
        audio.set_bus_gain(AudioBus::Music, 0.25).unwrap();
        render(audio);
    }
    for args in ["'0', nil", "0.75, '0.5'"] {
        eval(&mut app, &format!("assert(mp.play_sfx({args}) == false)"));
    }
    for (args, gain, pitch, bus) in [
        ("0", 1., 1., AudioBus::Sfx),
        ("0, '0.5'", 0.5, 1., AudioBus::Sfx),
        ("0, 8", 2., 1., AudioBus::Sfx),
        ("0, -1", 0., 1., AudioBus::Sfx),
        ("0, nil, nil, nil", 1., 1., AudioBus::Sfx),
        ("0, 3, 4, 'music'", 2., 4., AudioBus::Music),
        ("0, 1, 0.25, 'sfx'", 1., 0.25, AudioBus::Sfx),
    ] {
        eval(&mut app, &format!("assert(mp.play_sfx({args}) == true)"));
        expected.play_on_bus(clip, bus, gain, pitch, false).unwrap();
        let samples = render(app.audio_mut().unwrap());
        assert_eq!(samples, render(&mut expected), "{args}");
        assert_eq!(samples.iter().any(|s| *s != 0.), gain > 0.);
    }
}

#[test]
fn empty_bank_accepts_silent_misses_and_audible_notes() {
    let mut app = app();
    let bank = ClipBank::new().into_shared();
    let mut expected = AudioHandle::null(bank.clone());
    app.set_audio(AudioHandle::null(bank));
    for audio in [&mut expected, app.audio_mut().unwrap()] {
        audio.set_bus_gain(AudioBus::Music, 0.25).unwrap();
    }
    eval(&mut app, "assert(mp.play_sfx(4294967295, nil, 1))");
    assert_eq!(render(app.audio_mut().unwrap()), [0.; 1024]);
    render(&mut expected);
    eval(&mut app, "assert(mp.play_note('sine', 440, 0.1))");
    expected
        .play_note(SynthNote::new(Waveform::Sine, 440., 0.1, 1.), AudioBus::Sfx)
        .unwrap();
    let samples = render(app.audio_mut().unwrap());
    assert!(samples.iter().any(|s| *s != 0.));
    assert_eq!(samples, render(&mut expected));
    eval(
        &mut app,
        r#"
        assert(mp.play_note('square', 20, 0.001, 0, 'music'))
        assert(mp.play_note('triangle', 20000, 30, 1, 'sfx'))
        assert(mp.play_note('saw', 440, 1, nil, nil))
        assert(mp.play_note('noise', 440, 1, 0.5, 'music'))
        "#,
    );
    for (wave, hz, seconds, gain, bus) in [
        (Waveform::Square, 20., 0.001, 0., AudioBus::Music),
        (Waveform::Triangle, 20000., 30., 1., AudioBus::Sfx),
        (Waveform::Saw, 440., 1., 1., AudioBus::Sfx),
        (Waveform::Noise, 440., 1., 0.5, AudioBus::Music),
    ] {
        expected
            .play_note(SynthNote::new(wave, hz, seconds, gain), bus)
            .unwrap();
    }
    assert_eq!(render(app.audio_mut().unwrap()), render(&mut expected));
}

#[test]
fn malformed_calls_consume_no_slots_and_full_ring_recovers_after_drain() {
    assert_eq!((COMMAND_CAPACITY, MAX_VOICES), (256, 32));
    let mut app = app();
    app.set_audio(AudioHandle::null(ClipBank::new().into_shared()));
    eval(
        &mut app,
        r#"
        local s, n = mp.play_sfx, mp.play_note
        local nan, inf, bad = 0/0, 1/0, string.char(255)
        assert(s() == false and s(nil) == false and s({}, 1) == false)
        assert(s(0, nan) == false and s(0, 1e100) == false)
        assert(s('0', nil, nil) == false and s(0, '1', 1) == false)
        assert(s(0, nil, '1') == false and s(0, nil, nil, 1) == false)
        assert(s(0, 1, 1, nil, nil) == false)
        assert(n() == false and n('sine', 440) == false)
        assert(n('sine', 440, 1, nil, nil, nil) == false)
        assert(n('sine', '440', 1) == false and n('sine', 440, '1') == false)
        assert(n('sine', 440, 1, '1') == false)
        for _, x in {false, {}, bad, nan, inf, -inf} do
            assert(s(x, nil, 1) == false and s(0, x, 1) == false and s(0, nil, x) == false)
            assert(n('sine', x, 1) == false and n('sine', 440, x) == false)
            assert(n('sine', 440, 1, x) == false)
        end
        for _, x in {-1, 0.5, 4294967296, 4294967295.5} do
            assert(s(x) == false and s(x, 1) == false and s(x, nil, 1) == false)
        end
        for _, x in {0.2499999999, 4.000000001, 1e100} do
            assert(s(0, 1, x) == false)
        end
        for _, x in {false, 1, {}, bad, 'Music', 'sfx\0', 'master'} do
            assert(s(0, nil, nil, x) == false and n('sine', 440, 1, nil, x) == false)
        end
        for _, x in {false, 1, {}, bad, 'Sine', 'sine\0', 'pulse'} do
            assert(n(x, 440, 1) == false)
        end
        assert(n('sine', 19.99999999, 1) == false and n('sine', 20000.00001, 1) == false)
        assert(n('sine', 440, 0.000999999999) == false and n('sine', 440, 30.00000001) == false)
        assert(n('sine', 440, 1, -1e-60) == false and n('sine', 440, 1, 1.00000001) == false)
        for i = 1, 128 do
            assert(s(0, nil, 1) == true and n('square', 440, 0.01) == true)
        end
        assert(s(0) == false and n('square', 440, 0.01) == false)
        "#,
    );
    render(app.audio_mut().unwrap());
    eval(
        &mut app,
        "assert(mp.play_sfx(0) and mp.play_note('noise', 440, 1))",
    );
}
