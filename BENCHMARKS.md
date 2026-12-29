# MindPalace Benchmarks & Agent-Surface Budgets

This file records MindPalace's enforced size/context ceilings, verified runtime
gates, and an honest cross-engine comparison context (snapshot dated
2026-12-28).

## Enforced ceilings & measured budgets

| Surface | Budget / Ceiling | Measured / Status |
|---|---|---|
| `mp mcp --tools` (12 tools) | `<= 8,192 B` | Lean JSON-RPC 2.0 schema (~1.6K–2K est. tokens) |
| `mp capabilities --json` | `<= 24,576 B` | On-demand CLI manifest (KV-cache-stable, sorted keys) |
| `mp schema digest` (2D) | `<= 2,048 B` | `2,047 B` (SHA-256 `2d468808be3907b6dbe1922900f10dea5a5e6778366f1d5f484c22188ee3dbf0`) |
| `mp schema digest --3d` | `<= 1,024 B` | `569 B` |
| `llms.txt` | `< 2,048 B` (LF & CRLF) | Enforced by `docs_contract` |
| `docs/QUICKSTART.md` fast-start ramp | `<= 4,500 B` | `2,227 B` (LF) |
| Embedded Skill Pack (7 files) | `<= 22,528 B` total CRLF | `references/*.md` `<= 20,480 B` with `>= 2,048 B` CRLF headroom |
| Base `arm64-v8a` release APK | `< 5,000,000 B` (~4.77 MiB) | `4,683,386 B` (4.68 MB, `m2_arcade` M18.1) |
| Opt-in scripting APK | Separate measurement (`< 6,000,000 B`, not a gate) | `5,763,905 B` (5.76 MB, `m2_arcade` M18.1) |
| Zero-allocation suites | `0` Rust heap allocations after warm-up | `18/18` `--release --locked` suites (`31/31` tests) × 2 toolchains (`36/36`) |
| Determinism matrix | 6 locked 600-tick hashes × 2 toolchains × 2 profiles | `24/24` passing (`scripts/verify-determinism-matrix.sh`) |

## Agent-first comparison context (21 engines, 2026-12-28)

MindPalace does **not** claim the fewest raw documentation bytes. Two distinct
metrics are frequently conflated:

1. **Docs entry-ramp bytes** — how many bytes of documentation a reader traverses
   before the first actionable command. The dedicated fast-start ramp
   ([`docs/QUICKSTART.md`](docs/QUICKSTART.md), **`2,227 B`**) cuts cold-start
   reading from `28,161 B` down to `2,227 B` (below PixiJS's `5,527 B` on the
   measured comparison). This is kept distinct from the full `README.md` +
   `GETTING_STARTED.md` structural reading path (`28,161 B`; for reference, the
   measured Godot 4.8 baseline on that path was `80,245–160,021 B`).
2. **Headless self-verification & bounded MCP tool-surface cost** — whether an
   agent can edit, validate, deterministically replay, capture, and audit a game
   **without an open GUI editor**, and how many tokens the MCP tool definitions
   consume up front in every prompt:

| Tool surface | Estimated tool-definition tokens | Open GUI editor required? |
|---|---:|---|
| MindPalace `mp mcp` (12 tools, `<= 8,192 B`) | ~1.6K–2K est. tokens | No (headless CLI & stdio MCP) |
| Godot MCP servers (community range) | ~9.5K–44.5K tokens | Typically yes |
| Unity MCP servers (community range / `unity mcp`) | ~14.9K–85.8K tokens (`~27.7K` on `unity mcp`) | Typically yes |
| Unreal MCP (Epic) | ~28K–77K tokens | Yes |

### Methodology caveats

- **Bytes ≠ tokens.** Byte ceilings enforced in CI (`<= 8,192 B` for `mp mcp --tools`)
  are approximate token proxies (~4 bytes/token for compact JSON/ASCII); actual
  token counts vary by tokenizer.
- **No mixed tokenizers.** External MCP figures come from point-in-time
  2026-12-28 snapshots across differing tool counts and schemas, not a single
  controlled benchmark harness running identical tasks.
- **Separate concerns.** Runtime performance (`0.27 ms/step` average at 256
  bodies in an earlier release `mp bench --physics` measurement), APK size,
  docs entry-ramp bytes, and MCP schema overhead measure different properties
  and should not be collapsed into one score.

## Related docs

- [Quickstart](docs/QUICKSTART.md), [CLI reference](docs/CLI_REFERENCE.md), [Architecture](docs/ARCHITECTURE.md), [Agent workflow](docs/AI_AGENT_WORKFLOW.md), and [llms.txt](llms.txt).
