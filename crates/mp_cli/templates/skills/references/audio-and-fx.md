# Audio & FX reference

## Buses, pitch, WAV

```rust
use mp_runtime::prelude::*;

let mut bank = ClipBank::new();
let hit: ClipId = bank.add_wav(include_bytes!("hit.wav"))?;   // PCM16/float32 → 48 kHz stereo
let mut audio = AudioHandle::null(bank.into_shared());        // or AudioHandle::new(..) for a device

audio.play_on_bus(hit, AudioBus::Sfx, 0.9, 1.15, false)?;    // gain, pitch (0.25..=4.0), looping
audio.set_bus_gain(AudioBus::Music, 0.4)?; // ramped, even while muted
audio.set_bus_muted(AudioBus::Music, true)?; // gain preserved
audio.set_master_gain(0.8)?;
audio.set_clip_gain(hit, 0.0)?; // fade-out
```

Use `add_wav` for short SFX (≤ 30 s); longer music streams Ogg via
`GameApp::open_music_stream(ogg_bytes)` on `AudioBus::Music`.
`ClipBank::add_samples` accepts stereo PCM frames without a WAV container.

## Tweens (Rust API)

```rust
let mut pool = TweenPool::new();
pool.tween(StableId(1), TweenProperty::Position, [0.0, 0.0, 0.0, 0.0], [100.0, 50.0, 0.0, 0.0], 1.0, Easing::EaseOutQuad);
pool.update(1.0 / 60.0);
let mut writes = [TweenWrite::default(); mp_runtime::tween::MAX_TWEENS];
let n = pool.apply_into(&mut world, &mut writes);
```

## Particles (Rust API)

```rust
let mut particles = ParticlePool::new(42); // deterministic seed
let spec = EmitterSpec { rate: 30.0, lifetime: 1.0, ..EmitterSpec::default() };
particles.emit(&spec, [270.0, 600.0], 16);      // burst
particles.emit_timed(&spec, [270.0, 600.0], dt); // rate-driven
particles.update(dt);
particles.emit_into(&mut out);                   // &self — usable from quads_into
```

`app.particles_mut()` owns a rendered pool; `emit_in_aabb` samples the box,
`emit_into_layer` sets depth. The reuse cursor persists after particles expire;
match emission history when comparing state hashes.

## Transitions

The game owns the transition controller; swap scenes on `Swapped`.

```rust
let mut t = SceneTransition::new(TransitionKind::Fade, 0.3, 0.3);
t.begin();
match t.update(dt) {
    TransitionEvent::Swapped => { /* swap scene now */ }
    TransitionEvent::Finished => {}
    TransitionEvent::None => {}
}
let alpha = t.alpha(); let [ox, oy] = t.offset(canvas, 800.0);
```

## Flipbooks

Scene-driven (see `scene-and-ui.md`); Rust-side pool:

```rust
let mut flips = FlipbookPool::from_defs(&scene.flipbooks);
flips.update(dt);
flips.emit_into(&world, &atlases, &mut out);
```
