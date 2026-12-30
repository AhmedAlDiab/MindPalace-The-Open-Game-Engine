---
name: mindpalace
description: Build and verify MindPalace games with mp, Rust and Luau.
---
<!-- mp_skill_pack: 34 pack_version: 34 api_digest: 06b2ecf3cf33dc1a -->

Call `mp capabilities --json` first for CLI commands, not Luau `mp.*`.

| Task intent | Read |
|---|---|
| Luau, Rust, ECS, plugins, storage, gestures, 3D/physics | `references/rust-api.md` |
| Scenes, UI, grid, snap, rev/undo, bake mesh, 3D schema | `references/scene-and-ui.md` |
| Audio, synth, motion, particles, animation, geometry | `references/audio-and-fx.md` |
| Ads, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release, audits | `references/android-release.md` |

Loop (`--json`): `mp map` → `mp graph build|query` (`mp_graph`) → `mp check --no-audio`
→ `mp sim --until <c>` → `mp snap --input --expect-text` → `mp script run`
→ `mp scene set|patch --expect-rev R --dry-run` → `mp build web|android --release`. Never edit `android/`.
