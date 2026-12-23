---
name: mindpalace
description: Build and verify MindPalace games with mp, Rust and Luau.
---
<!-- mp_skill_pack: 32 pack_version: 32 api_digest: 2c5b4205d6194c68 -->

Call `mp capabilities --json` first for CLI commands, not Luau `mp.*`.

| Task intent | Read |
|---|---|
| Luau, Rust, ECS, plugins, storage, gestures, 3D/physics | `references/rust-api.md` |
| Scenes, UI, grid, snap, rev/undo, bake mesh, 3D schema | `references/scene-and-ui.md` |
| Audio, synth, motion, particles, animation, geometry | `references/audio-and-fx.md` |
| Ads, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release, audits | `references/android-release.md` |

Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`
→ `mp scene set|patch --expect-rev R --dry-run --json` →
`mp build android --release --apk --aab --json`. Never edit `android/`.
