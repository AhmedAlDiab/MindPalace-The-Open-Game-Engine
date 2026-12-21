# AGENTS.md — Building Games with MindPalace

Read [llms.txt](llms.txt) first. This file is for AI agents building games on MindPalace.

## First Step

Call `mp capabilities --json` first; use nothing not listed. For task-specific discovery, run `mp help search "<phrase>" --json` and open only the returned `.agents/skills/mindpalace/references/*.md` file.

## Workflow

1. Scaffold with `mp new <dir> --name <N> [--template empty|2d-arcade|rust] [--genre arcade|puzzle|grid|card]`.
2. Inspect with `mp map <dir> --json` and `mp validate <dir> --json` (record `rev`).
3. Edit scenes surgically with `mp scene set|patch <file> ... --expect-rev <rev> --dry-run --json` (exit `5` on stale rev; revert one step with `mp scene undo <file> --json`).
4. Verify with `mp check <dir> --json`, `mp sim <dir> --json`, and `mp snap --scene scenes/main.scene.json --matrix --json`.
5. Build release artifacts with `mp build android --release --apk --aab --json`.

## Rules

- Rust games use `mp_runtime::prelude::*`; never import engine internals.
- Never edit `android/`; `mp build android` and `mp doctor --repair-shell` own it.
- Never edit engine sources, schemas, or engine tests to make a game check pass; fix the game scene or game code instead.
- Never introduce wall-clock time or OS entropy into fixed-timestep simulation.

## Docs

- [llms.txt](llms.txt)
- [docs/AI_AGENT_WORKFLOW.md](docs/AI_AGENT_WORKFLOW.md)
- [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md)
