# {name}

A MindPalace game: deterministic 60 Hz simulation and strict JSON scenes.

## Hard rules

- Call `mp capabilities --json` first; use nothing not listed.
- Rust games use `mp_runtime::prelude::*`; never edit `android/` or engine sources.
- Loop: `mp map --json` → `mp check --json` → `mp sim --json` → `mp snap --json`.
- Read snap `ui` diagnostics first; no wall clock/OS entropy.

## Commands

- `mp capabilities --json` / `mp help search "<phrase>" --json`
- `mp new <dir> --name <N> [--template empty|2d-arcade|rust]`
- `mp validate|map|check <dir> --json`
- `mp sim <dir> --ticks 600 --seed 42 [--expect <hash>] --json`
- `mp scene set|patch <file> ... --expect-rev <r> --dry-run --json` / `undo`
- `mp doctor <dir> --api-diff --json`
- `mp snap --scene scenes/main.scene.json --json --out frame.png`
- `mp build android --release --apk --aab --json`

Task routing: `.agents/skills/mindpalace/SKILL.md`.
Snapshot schema: {SNAPSHOT_SCHEMA_URL}
