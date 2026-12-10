# {name}

A MindPalace game. Deterministic 60 Hz simulation; scenes are strict JSON.

## Hard rules

- Rust games: `use mp_runtime::prelude::*;` — never import engine internals.
- Never read or edit `android/` by hand; `mp build android` owns it.
- Iterate text-first: `mp validate --json` → `mp sim --json` → `mp snap --json`.
- Read `ui` diagnostics in snap JSON before opening the PNG.
- Determinism is sacred: no wall clock / OS entropy in simulation code.

## Commands

- `mp new <dir> --name <N> [--template empty|2d-arcade|rust]`
- `mp validate <dir> --json` — schema + asset checks (exit 1)
- `mp sim <dir> --ticks 600 --seed 42 [--expect <hash>] --json` (exit 3 on divergence)
- `mp snap --scene scenes/main.scene.json --json --out frame.png`
- `mp build android --release --apk --aab --json`

Task routing (which reference to read): `.agents/skills/mindpalace/SKILL.md`.
Snapshot schema: {SNAPSHOT_SCHEMA_URL}
