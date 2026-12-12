# MindPalace skill pack — routing table

pack_version: 12
api_digest: 45950ba1ea69508f

Read exactly one reference per task. All APIs below are verified against
the engine; nothing here is invented.

| Task intent | Read |
|---|---|
| Rust gameplay code, ECS, plugins, storage | `references/rust-api.md` |
| Scenes, UI trees, themes, overlays, snap diagnostics | `references/scene-and-ui.md` |
| Audio buses/pitch/WAV, tweens, particles, flipbooks | `references/audio-and-fx.md` |
| Ads, banners, consent, billing, Play Games, cloud saves | `references/play-services.md` |
| Store metadata, icons, release builds, audit scripts | `references/android-release.md` |

Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`
→ fix (surgical `mp scene set|patch --dry-run --json`) →
`mp build android --release --apk --aab --json`. Never edit `android/`.
