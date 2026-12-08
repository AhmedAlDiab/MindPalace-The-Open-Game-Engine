//! Shared gameplay plugin used by both the host binary and the Android library.
//!
//! Both targets compile the same `audio`, `components`, and `systems` modules at
//! their crate root, so this file only owns the registration list and the
//! procedural audio bank. Keeping the plugin here lets `[lib]` remain a pure
//! `cdylib` (required for Android Fat LTO) while `src/main.rs` keeps a working
//! static host without linking an `rlib`.

use mp_runtime::{FixedStage, GameApp, GamePlugin};

/// Component and fixed-system registration for Star Sweeper.
#[derive(Clone, Copy, Debug, Default)]
pub struct StarSweeper;

impl GamePlugin for StarSweeper {
    fn register(&self, app: &mut GameApp) {
        use crate::components::{Asteroid, Bullet, GameDirector, Player, Pulse};
        use crate::systems::{
            cleanup_and_hud, collide, initialize, input_and_restart, move_entities, spawn_and_fire,
        };

        app.register_component::<GameDirector>("StarSweeperDirector");
        app.register_component::<Player>("StarSweeperPlayer");
        app.register_component::<Bullet>("StarSweeperBullet");
        app.register_component::<Asteroid>("StarSweeperAsteroid");
        app.register_component::<Pulse>("StarSweeperPulse");

        app.add_fixed_system(FixedStage::PreUpdate, initialize);
        app.add_fixed_system(FixedStage::Update, input_and_restart);
        app.add_fixed_system(FixedStage::Update, spawn_and_fire);
        app.add_fixed_system(FixedStage::Update, move_entities);
        app.add_fixed_system(FixedStage::Update, collide);
        app.add_fixed_system(FixedStage::PostUpdate, cleanup_and_hud);
    }

    fn audio_bank(&self) -> Option<std::sync::Arc<mp_audio::ClipBank>> {
        let mut bank = mp_audio::ClipBank::new();
        for clip in [
            crate::audio::Clip::Shot,
            crate::audio::Clip::Impact,
            crate::audio::Clip::Explosion,
            crate::audio::Clip::Pulse,
            crate::audio::Clip::GameOver,
        ] {
            let id = bank.add_samples(crate::audio::generate(clip)).ok()?;
            debug_assert_eq!(id.0 as usize, clip as usize);
        }
        Some(bank.into_shared())
    }
}
