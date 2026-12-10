//! Compile guarantee for the `rust-api.md` skill-pack snippet.
//!
//! Every `mp new` project ships `.agents/skills/mindpalace/references/
//! rust-api.md`, and agents copy its `MyGame` skeleton verbatim. This test
//! compiles that skeleton with nothing but `use mp_runtime::prelude::*;`, so a
//! prelude regression can never silently break agent-written games again.
//!
//! The only deviation from the reference text is the WAV source: the doc uses
//! `include_bytes!("hit.wav")`, while this test synthesizes the same bytes so
//! the engine crate carries no binary fixture.

use mp_runtime::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct MyState {
    score: u32,
}

#[derive(Default)]
pub struct MyGame;

impl GamePlugin for MyGame {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<MyState>("MyState");
        app.add_fixed_system(FixedStage::Update, my_system);
    }
    fn audio_bank(&self) -> Option<Arc<ClipBank>> {
        let mut bank = ClipBank::new();
        bank.add_wav(&hit_wav()).ok()?;
        Some(bank.into_shared())
    }
}

fn my_system(app: &mut GameApp) {
    for ev in app.touch_events() {
        let _ = ev; // TouchEvent { pointer_id, x, y, phase, timestamp_us }
    }
    let _ = app.rng_mut().next_f32(); // DeterministicRng
}

/// One 48 kHz PCM16 mono frame: the smallest WAV `ClipBank::add_wav` accepts.
fn hit_wav() -> Vec<u8> {
    let samples: [i16; 2] = [-12_000, 12_000];
    let data_bytes = samples.len() * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&48_000u32.to_le_bytes()); // sample rate
    wav.extend_from_slice(&96_000u32.to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[test]
fn rust_api_skeleton_builds_a_clip_bank_from_the_prelude() {
    let bank = MyGame.audio_bank().expect("synthesized WAV decodes");
    assert_eq!(bank.len(), 1, "the skeleton adds exactly one clip");
}

#[test]
fn state_component_round_trips_through_the_registry_types() {
    let state = MyState { score: 7 };
    let json = serde_json::to_string(&state).unwrap();
    let back: MyState = serde_json::from_str(&json).unwrap();
    assert_eq!(back.score, 7);
}
