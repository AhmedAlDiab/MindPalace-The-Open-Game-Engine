# Audio & motion

`use mp_runtime::prelude::*;`

```rust
let mut bank = ClipBank::new();
let hit = bank.add_wav(include_bytes!("hit.wav"))?;
let mut audio = AudioHandle::null(bank.into_shared());
audio.play_on_bus(hit, AudioBus::Sfx, 0.9, 1.15, false)?;
audio.set_bus_gain(AudioBus::Music, 0.4)?;
audio.set_bus_muted(AudioBus::Music, true)?;
audio.set_master_gain(0.8)?;
audio.set_clip_gain(hit, 0.0)?;
```

WAV: PCM16/float32, <=30 s; `add_samples` takes stereo PCM.
Long music: `app.open_music_stream(ogg_bytes)` on Music. Pitch: 0.25..=4.

```rust
let mut spring = Spring1d::new(0., SpringConfig::bouncy())?;
spring.set_target(1.);
let x = spring.step(dt);
```

`Spring2d` takes `[x,y]`; configs: `snappy`, `bouncy`, `critically_damped`.
Use world dt; invalid dt is a no-op.

```rust
let spec = TweenSpec::new(id, TweenProperty::Position,
    [0.;4], [100.,50.,0.,0.], 1., Easing::EaseOutQuad)?;
let handle = app.timelines_mut().start(
    TweenTimeline::new(7).then(spec).with(spec).delay(0.2))?;
```

`then` advances; `with` shares the preceding tween's start; `delay` waits.
`completed_timeline_tags()` reads tags; `cancel(handle)` validates generations.
32 timelines, 16 steps; sticky builder errors, atomic start.
Legacy: `app.tweens_mut().tween(...)`. Standalone `TweenPool`: `update(dt)`,
`apply_into(world, writes)`; initialize writes as
`[mp_runtime::tween::TweenWrite { id, property: TweenProperty::Position, value: [0.;4] }; 256]`.

Register `FlipbookClip { atlas, frames, fps, looping, z_layer }` with
`app.flipbooks_mut().register_clip(clip)?` on load:

```rust
let sm = AnimStateMachine::new().state(0, AnimState::new(clip_id).marker(0, 9));
let handle = app.start_animation(id, sm, 0)?;
app.anim_sms_mut().set_state(handle, 0)?;
```

`transition(from,trigger,to)` + `trigger(handle,tag)` changes state;
`AnimState::on_complete` carries time. `stop_animation(handle)` cancels.
32 shared flipbooks, 8 states, 16 transitions, 8 markers/state; fps*speed<=3840.
Frame-0/crossed/wrap markers emit via `anim_events()` (128/tick).
Tags/events last through next tick systems, replaced at motion phase, even paused.
Snap reports nonzero `dropped_tweens`, `dropped_timelines`, `dropped_anim_events`.

`app.particles_mut()`: `emit`, `emit_timed`, `emit_in_aabb`, `emit_into_layer`.
Match emission history for hashes. `SceneTransition::new(kind,out,in)`:
`begin()`, `update(dt)`; swap on `TransitionEvent::Swapped`; `alpha()`/`offset()`.

M15.1 synth (0-alloc): `Waveform::{Sine,Square,Triangle,Saw,Noise}`, `Adsr`, `SynthNote`,
`Scale`, `Chord`, `midi_to_hz`, `scale_midi`, `chord_midi`, `bake_synth_clip`,
`play_note`/`play_note_at_frame`. `ComboPitchLadder`/`CooldownGate` throttle bursts.
`mp gen sfx [PATH] --preset click,pop,chime,win,fail,slice,impact,ping,pluck --seed 42 --out assets/sfx --json`.
