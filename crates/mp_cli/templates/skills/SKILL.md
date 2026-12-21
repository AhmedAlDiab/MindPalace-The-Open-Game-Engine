---
name: mindpalace
description: Build and verify deterministic MindPalace games with the mp CLI and Rust APIs.
---
<!-- mp_skill_pack: 30 pack_version: 30 api_digest: 70aa7e5262779d4d -->

Call `mp capabilities --json` first; use nothing not listed. Read one reference per task.

| Task intent | Read |
|---|---|
| Rust, ECS, plugins, storage, gestures, 3D/physics | `references/rust-api.md` |
| Scenes, UI, snap audits, rev/undo, bake mesh, 3D schema | `references/scene-and-ui.md` |
| Audio, synth, springs, timelines, particles, animation | `references/audio-and-fx.md` |
| Ads, banners, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release builds, audit scripts | `references/android-release.md` |

Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`
→ `mp scene set|patch --expect-rev R --dry-run --json` →
`mp build android --release --apk --aab --json`. Never edit `android/`.
