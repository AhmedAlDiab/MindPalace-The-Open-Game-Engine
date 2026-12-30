---
name: mindpalace
description: Build and verify MindPalace games with mp, Rust and Luau.
---
<!-- mp_skill_pack: 34 pack_version: 34 api_digest: 820b2cdfc69396db -->

Call `mp capabilities --json` first for CLI commands, not Luau `mp.*`.

| Task intent | Read |
|---|---|
| Luau, Rust, ECS, plugins, storage, gestures, 3D/physics | `references/rust-api.md` |
| Scenes, UI, grid, snap, rev/undo, bake mesh, 3D schema | `references/scene-and-ui.md` |
| Audio, synth, motion, particles, animation, geometry | `references/audio-and-fx.md` |
| Ads, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release, audits | `references/android-release.md` |

Loop: `mp map --json` → `mp graph build --json` / `mp graph query` (`mp_graph` MCP)
→ `mp check --no-audio --json` → `mp sim --until <c> --json` → `mp snap --input --expect-text --json`
→ `mp script run` → `mp scene set|patch --expect-rev R --dry-run --json` →
`mp build web --compress-assets --package` / `mp build android --release --apk --aab --json`. Never edit `android/`.
