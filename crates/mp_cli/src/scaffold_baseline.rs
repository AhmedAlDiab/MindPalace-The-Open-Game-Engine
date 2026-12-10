//! Self-asserting determinism baseline for a fresh data-only scaffold.
//!
//! `AGENTS.md` locks the 600-tick / seed-42 state hash of the starter scene to
//! `04f1d8d81584f121`; every player build and the `rust-api.md` skill pack
//! quote that number. Asserting it in-process means a starter-scene edit, a
//! system-registration change or a hashing bug fails `cargo test` instead of
//! silently invalidating the documented guarantee.
//!
//! Runs on both the `empty` and `2d-arcade` data templates: they share
//! [`crate::project::starter_scene`], so one hash covers both.

use mp_runtime::GameApp;

const LOCKED_HASH: &str = "04f1d8d81584f121";

#[test]
fn fresh_scaffold_600_ticks_at_seed_42_matches_locked_hash() {
    let scene = crate::project::starter_scene("game");
    let mut app = GameApp::from_scene(scene, 42).expect("starter scene builds");
    app.run_ticks(600);
    let snapshot = app.snapshot();
    assert_eq!(snapshot.tick, 600);
    assert_eq!(
        snapshot.state_hash, LOCKED_HASH,
        "starter-scene determinism drifted: update AGENTS.md, the docs and the \
         skill pack together if the new hash is intentional"
    );
}
