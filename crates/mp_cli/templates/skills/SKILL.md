---
name: mindpalace
description: Build and verify deterministic MindPalace games with the mp CLI and Rust APIs.
---
<!-- mp_skill_pack: 26 pack_version: 26 api_digest: f5df1ed2563de915 -->

Read one reference per task. APIs are verified against the engine.

| Task intent | Read |
|---|---|
| Rust, ECS, plugins, storage, gestures, replay | `references/rust-api.md` |
| Scenes, UI trees, themes, overlays, snap diagnostics | `references/scene-and-ui.md` |
| Audio, springs, timelines, particles, animation | `references/audio-and-fx.md` |
| Ads, banners, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release builds, audit scripts | `references/android-release.md` |

Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`
→ fix (surgical `mp scene set|patch --dry-run --json`) →
`mp build android --release --apk --aab --json`. Never edit `android/`.
