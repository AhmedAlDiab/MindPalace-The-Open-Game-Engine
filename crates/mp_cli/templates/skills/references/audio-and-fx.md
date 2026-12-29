# Audio & motion

`use mp_runtime::prelude::*;` In `impl GamePlugin`:

```rust
fn audio_bank(&self) -> Option<Arc<ClipBank>> {
    let mut bank = ClipBank::new();
    bank.add_wav(include_bytes!("hit.wav")).ok()?;
    Some(bank.into_shared())
}
```

Use `add_wav`'s ID with its bank. Silent example (first clip):
```rust
let mut a = AudioHandle::null(MyGame.audio_bank().unwrap());
let hit = ClipId(0);
a.play_on_bus(hit, AudioBus::Sfx, 0.9, 1.15, false)?;
a.set_bus_gain(AudioBus::Music, 0.4)?;
a.set_bus_muted(AudioBus::Music, true)?;
a.set_master_gain(0.8)?;
a.set_clip_gain(hit, 0.0)?;
```

WAV: PCM16/float32 <=30s; `add_samples`: stereo PCM.
Music: `app.open_music_stream(ogg_bytes)`; pitch 0.25..=4.

Luau `mp.play_sfx(0,1,1.2,"sfx")`: u32 clip, gain clamped 0..2, pitch 0.25..4.
`mp.play_note("sine",440,0.1,1,"music")`: sine/square/triangle/saw/noise,
20-20000 Hz, 0.001-30s, gain 0..1. Defaults: gain/pitch 1, bus `sfx` (or `music`).
Need host handle/bank (empty OK for notes); absent/full: false. True: queued, not audible or clip found.

```rust
let mut spring = Spring1d::new(0., SpringConfig::bouncy())?;
spring.set_target(1.);
let x = spring.step(dt);
```

`Spring2d`: `[x,y]`; `snappy`, `bouncy`, `critically_damped`. World dt; invalid dt ignored.

```rust
let spec = TweenSpec::new(id, TweenProperty::Position,
    [0.;4], [100.,50.,0.,0.], 1., Easing::EaseOutQuad)?;
let handle = app.timelines_mut().start(
    TweenTimeline::new(7).then(spec).with(spec).delay(0.2))?;
```

`then` advances; `with` shares start. `completed_timeline_tags()`, generation-checked
`cancel(handle)`. 32 timelines, 16 steps; sticky errors, atomic start.
`app.tweens_mut().tween(...)` or `TweenPool`: `update(dt)`, `apply_into(world, writes)` with
`[mp_runtime::tween::TweenWrite { id, property: TweenProperty::Position, value: [0.;4] }; 256]`.

Load `FlipbookClip { atlas, frames, fps, looping, z_layer }`:

```rust
let clip_id = app.flipbooks_mut().register_clip(clip)?;
let sm = AnimStateMachine::new().state(0, AnimState::new(clip_id).marker(0, 9));
let handle = app.start_animation(id, sm, 0)?;
app.anim_sms_mut().set_state(handle, 0)?;
```

`transition(from,trigger,to)` + `trigger(handle,tag)`;
`AnimState::on_complete` carries time; `stop_animation(handle)`.
32 shared flipbooks, 8 states, 16 transitions, 8 markers/state; fps*speed<=3840.
`anim_events()` (128/tick): frame-0/crossed/wrap markers.
Tags/events replaced next motion phase even paused.
Snap: `dropped_tweens`, `dropped_timelines`, `dropped_anim_events` if nonzero.

`app.particles_mut()`: `emit`, `emit_timed`, `emit_in_aabb`, `emit_into_layer`.
Match emission history for hashes. `SceneTransition::new(kind,out,in)`:
`begin()`, `update(dt)`, `alpha()`/`offset()`.

Synth (0-alloc): `Waveform::{Sine,Square,Triangle,Saw,Noise}`, `Adsr`, `SynthNote`,
`Scale`, `Chord`, `midi_to_hz`, `scale_midi`, `chord_midi`, `bake_synth_clip`,
`play_note`/`play_note_at_frame`. `ComboPitchLadder`/`CooldownGate` throttle bursts.
`mp_audio::{AdsrEnvelope, tone_sweep, noise_burst, AudioCueQueue}` (48 kHz builders/cue queue).
`mp gen sfx [PATH] --preset click,pop,chime,win,fail,slice,impact,ping,pluck --seed 42 --out assets/sfx --json`.

`mp_core::geom` (0-alloc): `segment_intersection point_in_polygon slice_polygon_halfplane
triangulate_ear_clip ArcLengthTable sweep_circle_* predict_bounce_path lane_flow_steering`.
`mp_render_2d`: `PolygonBatch PolygonPipeline BlendMode2D StencilMaskTarget RevealMaskPass Material2dCache`.
`Material2d`: `app.set_material_params`.
