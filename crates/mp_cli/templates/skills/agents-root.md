# {name}

A MindPalace game: deterministic 60 Hz simulation and strict JSON scenes.

## Hard rules

- Rust games use `mp_runtime::prelude::*`; never import engine internals.
- Never edit `android/`; `mp build android` owns it.
- Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`.
- Read snap `ui` diagnostics before opening the PNG; no wall clock/OS entropy.

## Commands

- `mp new <dir> --name <N> [--template empty|2d-arcade|rust]`
- `mp validate|map|check <dir> --json` — validate, index, or gate
- `mp sim <dir> --ticks 600 --seed 42 [--expect <hash>] --json`
- `mp scene set|patch <file> ... --dry-run --json` — surgical edits
- `mp doctor <dir> --api-diff --json` — compare the project pack
- `mp snap --scene scenes/main.scene.json --json --out frame.png`
- `mp build android --release --apk --aab --json`

Task routing (which reference to read): `.agents/skills/mindpalace/SKILL.md`.
Snapshot schema: {SNAPSHOT_SCHEMA_URL}
