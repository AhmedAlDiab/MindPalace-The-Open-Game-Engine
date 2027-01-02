//! `mp` — the MindPalace headless toolchain.
//!
//! Every determinism claim in the docs is checked by these commands:
//! `mp validate` is strict, `mp sim` hashes a canonical snapshot, `mp snap`
//! renders the exact same `GameApp` through the offscreen SDF pass, and
//! `mp doctor` proves the local GPU can create a pipeline.
//!
//! Exit codes are part of the contract:
//!
//! | code | meaning |
//! |------|---------|
//! | 0 | success |
//! | 1 | scene/schema validation failed |
//! | 2 | missing or unreadable asset |
//! | 3 | simulation divergence |
//! | 4 | toolchain, GPU or render failure |
//! | 5 | scene revision conflict |
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).

mod agent_pack;
mod android_heap;
mod android_toolchain;
mod api_diff;
mod bake_atlas_command;
mod bake_font_command;
mod bake_mesh_command;
mod bake_spine_command;
mod batch_command;
mod bench_physics;
mod bisect_command;
mod budget_command;
mod build;
mod build_inputs;
mod build_log;
mod capabilities_command;
mod cargo;
mod cargo_manifest;
mod check_command;
mod checkpoint_command;
mod command_catalog;
mod diagnostic;
mod diagnostic_json;
mod diff;
mod diff_command;
mod doctor_gpu;
mod doctor_linux;
mod doctor_timing;
mod elf_align;
mod engine_discover;
mod engine_path;
mod explain_command;
mod fuzz_command;
mod gen_sfx_command;
mod genre_templates;
mod graph_command;
mod headless_env;
mod help_command;
mod host_settings;
mod icons;
mod install_command;
mod logcat_command;
mod manifest;
mod map_command;
mod mcp_command;
mod new_project;
mod new_project_layout;
mod perceive_analysis;
mod perceive_command;
mod playtest_command;
mod preview_server;
mod process_diag;
mod project;
mod rewind_command;
mod runner;
mod rust_tools;
mod save_command;
mod scaffold;
mod scaffold_3d;
#[cfg(test)]
mod scaffold_baseline;
mod scaffold_luau;
mod scaffold_paths;
mod scaffold_slice;
mod scene_command;
mod schema_component;
mod schema_digest;
mod script_check;
mod script_profile;
mod script_run;
mod serve_command;
mod signing;
mod sim_storage;
mod sim_targets;
mod sim_until;
mod snap_diff;
mod snap_expect_text;
mod snap_filmstrip;
mod snap_gif;
mod snap_matrix;
mod snap_overlay;
mod snap_perception;
mod snap_query;
mod snap_shots;
mod stage_guard;
mod suggest;
mod templates;
mod test_command;
mod toolchain_preflight;
mod trace_command;
mod validate_hints;
mod validate_project;
mod verify_artifacts;
mod verify_command;
mod verify_device;
mod verify_levels_command;
mod version_skew;
mod web_build;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, ExitCode};
use std::sync::Arc;
use std::time::Instant;

use clap::{Parser, Subcommand};
use mp_core::Color;
use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, Texture2D, fit_viewport};
use mp_schema::ValidationReport;
use serde_json::{Value, json};

/// Exit code for a scene or manifest that fails validation.
const EXIT_VALIDATION: u8 = 1;
/// Exit code for a missing/unreadable asset.
const EXIT_ASSET: u8 = 2;
/// Exit code for a simulation divergence.
const EXIT_DIVERGENCE: u8 = 3;
/// Exit code for a toolchain, GPU or render failure.
const EXIT_TOOLCHAIN: u8 = 4;
/// Exit code for a scene revision conflict (`--expect-rev` mismatch).
const EXIT_CONFLICT: u8 = 5;

#[derive(Parser)]
#[command(
    name = "mp",
    version,
    about = "MindPalace: deterministic 2D game engine toolchain",
    long_about = None,
    disable_help_subcommand = true
)]
struct Cli {
    /// MindPalace engine checkout (overrides MINDPALACE_HOME and the
    /// compiled-in/recorded roots; see `mp doctor`).
    #[arg(long, global = true)]
    engine_path: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum GraphCommand {
    /// Build or verify `.mp/graph/graph.json`.
    Build {
        /// Project directory or file inside a project.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Custom output artifact path (contained inside project root).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Rebuild in memory and exit 3 if the on-disk artifact differs.
        #[arg(long)]
        check: bool,
        /// Exit 5 if the computed digest does not match this SHA-256 hex.
        #[arg(long = "expect-digest")]
        expect_digest: Option<String>,
        /// Exit 1 if any diagnostic was recorded during extraction.
        #[arg(long)]
        strict: bool,
        /// Print stage timings to stderr only (never into JSON).
        #[arg(long)]
        timings: bool,
        /// Emit compact JSON summary.
        #[arg(long)]
        json: bool,
        /// Lift summary list caps (within the 32 KB stdout ceiling).
        #[arg(long)]
        verbose: bool,
    },
    /// Check whether `.mp/graph/graph.json` exists and is up to date.
    Status {
        /// Project directory or file inside a project.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Custom artifact path (contained inside project root).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Emit compact JSON status (`< 1 KB`).
        #[arg(long)]
        json: bool,
        /// List every stale file.
        #[arg(long)]
        verbose: bool,
    },
    /// Query `.mp/graph/graph.json` (find, callers, callees, blast, snippet).
    Query {
        /// Project directory or file inside a project.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Query operation: `find`, `callers`, `callees`, `blast`, or `snippet`.
        #[arg(long)]
        op: String,
        /// Symbol id, bare name, or substring query.
        #[arg(long)]
        symbol: Option<String>,
        /// Filter `find` results by node kind.
        #[arg(long)]
        kind: Option<String>,
        /// Traversal direction for `blast` (`reverse` or `forward`).
        #[arg(long, default_value = "reverse")]
        direction: String,
        /// Maximum BFS depth for `blast` (default 2, max 8).
        #[arg(long)]
        depth: Option<usize>,
        /// Maximum returned items.
        #[arg(long)]
        limit: Option<usize>,
        /// Maximum snippet bytes (default 2000).
        #[arg(long = "max-bytes")]
        max_bytes: Option<usize>,
        /// Scope filter for `find` (`src` or `all`).
        #[arg(long, default_value = "all")]
        scope: String,
        /// Exclude test files from `find` results.
        #[arg(long = "exclude-tests")]
        exclude_tests: bool,
        /// Include `unknown`-confidence edges in `blast`.
        #[arg(long = "include-ambiguous")]
        include_ambiguous: bool,
        /// Custom artifact path (contained inside project root).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Allow querying a stale artifact.
        #[arg(long = "allow-stale")]
        allow_stale: bool,
        /// Emit compact JSON result.
        #[arg(long)]
        json: bool,
        /// Lift default result caps (within 32 KB ceiling).
        #[arg(long)]
        verbose: bool,
    },
}

#[derive(clap::Args)]
struct VerifyArtifactsArgs {
    /// Positional `.apk` or `.aab` archive path.
    path: Option<PathBuf>,
    #[arg(long)]
    apk: Option<PathBuf>,
    #[arg(long)]
    aab: Option<PathBuf>,
    #[arg(long)]
    so: Option<PathBuf>,
    #[arg(long)]
    symbols: Option<PathBuf>,
    #[arg(long)]
    expect_feature: Option<String>,
    #[arg(long)]
    skip_size_gate: bool,
    #[arg(long)]
    strict: bool,
    /// Optional explicit archive size ceiling in bytes.
    #[arg(long = "max-bytes")]
    max_bytes: Option<u64>,
    /// Required ABI directory name (repeatable, e.g. `arm64-v8a`).
    #[arg(long = "require-abi")]
    require_abi: Vec<String>,
    /// Explicitly allow unsigned archives.
    #[arg(long = "allow-unsigned", conflicts_with = "require_signed")]
    allow_unsigned: bool,
    /// Fail closed with exit 3 when the archive is unsigned.
    #[arg(long = "require-signed", conflicts_with = "allow_unsigned")]
    require_signed: bool,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    verbose: bool,
}

#[derive(clap::Args)]
struct VerifyDeviceArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
    #[arg(long)]
    apk: Option<PathBuf>,
    #[arg(long)]
    package: Option<String>,
    #[arg(long, default_value = ".MainActivity")]
    activity: String,
    #[arg(long)]
    serial: Option<String>,
    #[arg(long, default_value_t = 3)]
    wait_seconds: u64,
    #[arg(long, default_value_t = 0)]
    lock_cycles: u32,
    #[arg(long)]
    skip_install: bool,
    #[arg(long)]
    expect_bridge: bool,
    /// Press Android Back, verify backgrounding, relaunch, and check lifecycle/surface/frame markers.
    #[arg(long = "test-back")]
    test_back: bool,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Install an Android APK via adb and optionally launch it.
    Install {
        /// Project directory (defaults to current directory).
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Explicit APK file path (otherwise uses latest built APK).
        #[arg(long)]
        apk: Option<PathBuf>,
        /// Target adb device serial.
        #[arg(long)]
        serial: Option<String>,
        /// Launch the app after installing.
        #[arg(long)]
        launch: bool,
        /// Emit compact JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Read package-filtered Android logcat output via adb.
    Logcat {
        /// Project directory (defaults to current directory).
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Android application package id override.
        #[arg(long)]
        package: Option<String>,
        /// Target adb device serial.
        #[arg(long)]
        serial: Option<String>,
        /// Maximum trailing lines to return.
        #[arg(long, default_value_t = 100)]
        lines: usize,
        /// Include only fatal/error lines.
        #[arg(long)]
        fatal_only: bool,
        /// Clear the logcat buffer before reading.
        #[arg(long)]
        clear: bool,
        /// Emit compact JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Create a new project with a scene, schema and AGENTS.md.
    New {
        /// Directory to create.
        path: PathBuf,
        /// Project name. Defaults to the directory name.
        #[arg(long)]
        name: Option<String>,
        /// Project template: `empty` (default), `2d-arcade` (arcade starter
        /// scene), `rust` (standalone Cargo project), `luau` (scripted starter),
        /// `3d` (standalone 3D `RenderStage` starter), or `slice` (playable
        /// vertical-slice starter passing `mp snap --matrix` and `mp verify`).
        #[arg(long)]
        template: Option<String>,
        /// Standalone genre starter skeleton: `arcade`, `puzzle`, `grid` or `card`.
        #[arg(long, value_name = "GENRE")]
        genre: Option<String>,
        /// Optional manifest orientation: `portrait` or `landscape`.
        #[arg(long, value_name = "ORIENTATION")]
        orientation: Option<String>,
        /// Optional logical canvas size `<W>x<H>` (each side `64..=8192`).
        #[arg(long, value_name = "WxH")]
        canvas: Option<String>,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Validate the main scene of a project (or a scene file).
    Validate {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Run compact Cargo tests and optional Clippy diagnostics.
    Test {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        clippy: bool,
        #[arg(long)]
        filter: Option<String>,
        #[arg(long)]
        release: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        verbose: bool,
    },
    /// Save, restore, diff, or list local project checkpoints (never touches `.git`).
    Checkpoint {
        /// Checkpoint operation.
        #[command(subcommand)]
        action: CheckpointAction,
    },
    /// Run Rust, scene, simulation and snapshot checks as one gate.
    Check {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = 600)]
        ticks: u64,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        input: Option<PathBuf>,
        /// UTC date observed by the simulation.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        #[arg(long)]
        expect: Option<String>,
        #[arg(long = "expect-state")]
        expect_state: Option<PathBuf>,
        #[arg(long = "skip-snap")]
        skip_snap: bool,
        #[arg(long = "skip-matrix")]
        skip_matrix: bool,
        /// Skip the `verify-levels` stage even when `levels/` is present.
        #[arg(long = "skip-levels")]
        skip_levels: bool,
        /// Pass `--no-default-features` to host `cargo clippy` and `cargo test` for ALSA-free Linux CI.
        #[arg(long = "no-audio")]
        no_audio: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        verbose: bool,
    },
    /// Build or inspect the deterministic project knowledge graph.
    Graph {
        #[command(subcommand)]
        command: GraphCommand,
    },
    /// Index the scene, its asset references and the owning Cargo packages.
    Map {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap and list every entry.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Run the lean 12-tool JSON-RPC 2.0 MCP facade over stdio.
    Mcp {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Print the serialized MCP tool definitions (JSON) and exit.
        #[arg(long)]
        tools: bool,
        /// Enforce strict read-only mode (alias for `--mode strict`).
        #[arg(long)]
        read_only: bool,
        /// Execution policy mode (`open`, `cautious`, or `strict`).
        #[arg(long, value_enum, default_value_t = mcp_command::McpMode::Open)]
        mode: mcp_command::McpMode,
        /// Optional MCP helper subcommand (e.g. `configure`).
        #[command(subcommand)]
        subcommand: Option<McpSubcommand>,
    },
    /// Run the deterministic simulation.
    Sim {
        /// Number of 60 Hz ticks to run.
        #[arg(long, default_value_t = 600)]
        ticks: u64,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// JSON replay script with pointer events.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Write the canonical state JSON to this file.
        #[arg(long = "dump-state")]
        dump_state: Option<PathBuf>,
        /// Omit entities with `Visible: false` when writing `--dump-state`.
        #[arg(long = "visible-only")]
        visible_only: bool,
        /// Include sorted `targets` (`widgets` and `entities`) in `--json` output.
        #[arg(long = "dump-targets")]
        dump_targets: bool,
        /// Include plugin probe key/value pairs in `--json` output.
        #[arg(long)]
        probe: bool,
        /// Directory used to load and atomically persist headless storage slots.
        #[arg(long = "storage-dir", value_name = "DIR")]
        storage_dir: Option<PathBuf>,
        /// Pre-seed a storage key before tick 0 (`key=value`; repeatable).
        #[arg(long = "storage-seed", value_name = "KEY=VAL")]
        storage_seed: Vec<String>,
        /// Include sorted `storage` key/value pairs in `--json` output.
        #[arg(long = "dump-storage")]
        dump_storage: bool,
        /// Fail with exit code 3 when `state_hash` differs from this value.
        #[arg(long)]
        expect: Option<String>,
        /// Fail with exit code 3 and the first differing path when the canonical
        /// state differs from this JSON dump.
        #[arg(long = "expect-state")]
        expect_state: Option<PathBuf>,
        /// Stop simulation early when `<entity>.<Component>.<field>==<value>` (or `!=`) matches.
        #[arg(long, value_name = "PREDICATE")]
        until: Option<String>,
        /// Include wall-clock `elapsed_ms` in `--json` (breaks byte-identical
        /// output between runs; omitted by default).
        #[arg(long)]
        timings: bool,
        /// Emit deterministic per-frame gameplay telemetry (`json`, `jsonl`, or `csv`).
        #[arg(long, value_name = "FORMAT")]
        metrics: Option<String>,
        /// UTC date the run observes, `YYYY-MM-DD`. Defaults to 2026-01-01 so
        /// a daily seed replays identically.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Inject Unix seconds instead of a calendar date.
        #[arg(long, conflicts_with = "date", allow_hyphen_values = true)]
        time: Option<i64>,
        /// Reuse the prebuilt host runner binary without invoking `cargo build`.
        #[arg(long = "no-build")]
        no_build: bool,
        /// Optional Cargo profile forwarded when delegating to a compiled host binary.
        #[arg(long)]
        profile: Option<String>,
        /// Pass `--no-default-features` when building a compiled host binary (ALSA-free Linux CI).
        #[arg(long = "no-audio")]
        no_audio: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Find the first tick where a simulation diverges from a good baseline.
    Bisect {
        /// Last tick to compare, inclusive.
        #[arg(long, default_value_t = 600)]
        ticks: u64,
        /// Seed for the run under investigation.
        #[arg(long)]
        seed: Option<u64>,
        /// Input replay for the run under investigation.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Seed for the good baseline run.
        #[arg(long)]
        baseline_seed: Option<u64>,
        /// Input replay for the good baseline run.
        #[arg(long)]
        baseline_input: Option<PathBuf>,
        /// Canonical good state JSON used as a final-state expectation.
        #[arg(long = "expect-state")]
        expect_state: Option<PathBuf>,
        /// UTC date observed by both runs.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the compact JSON budget.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Inspect a deterministic tick window ending at `--at` with causal state diffs.
    Rewind {
        /// Target tick `T` to inspect.
        #[arg(long, default_value_t = 0)]
        at: u64,
        /// Number of sampled ticks ending at `--at` (`1..=64`).
        #[arg(long, default_value_t = rewind_command::DEFAULT_WINDOW)]
        window: u64,
        /// Tick stride between samples (`>= 1`).
        #[arg(long, default_value_t = 1)]
        step: u64,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Input replay JSON.
        #[arg(long)]
        input: Option<PathBuf>,
        /// UTC date observed by the simulation.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Filter diffs to a single entity name or numeric id.
        #[arg(long)]
        watch: Option<String>,
        /// Optional PNG capture rendered at target tick `--at`.
        #[arg(long, value_name = "PNG")]
        snap_out: Option<PathBuf>,
        /// Emit a compact entity/input diff between two ticks (`TICK_A TICK_B`).
        #[arg(long, num_args = 2, value_names = ["TICK_A", "TICK_B"])]
        diff: Option<Vec<u64>>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Include full frame diffs up to the 16 KB JSON ceiling.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Trace one entity across an inclusive tick range.
    Trace {
        /// Numeric id, `#id`, or unique entity name.
        #[arg(long, required = true)]
        entity: String,
        /// `N` means `0..=N`; ranges are inclusive.
        #[arg(long, default_value = "600")]
        ticks: String,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Input replay JSON.
        #[arg(long)]
        input: Option<PathBuf>,
        /// UTC date observed by the simulation.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Include as much of the timeline as fits in 32 KB.
        #[arg(long)]
        verbose: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Render one frame of a scene to a PNG file (or a batch with `--shots`).
    Snap {
        /// Scene file or project directory to render (defaults to current project for single-frame snap; optional with `--shots`).
        #[arg(long)]
        scene: Option<PathBuf>,
        /// Batch store screenshot specification JSON.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["diff", "matrix", "queries", "ascii", "dom", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        shots: Option<PathBuf>,
        /// Tick to simulate before rendering.
        #[arg(long, conflicts_with_all = ["gif", "filmstrip"])]
        tick: Option<u64>,
        /// Input replay JSON script to apply before rendering.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["shots", "diff", "queries"])]
        input: Option<PathBuf>,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Simulated UTC date (`YYYY-MM-DD`, defaults to `[sim].default_date` or `2026-01-01`).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Output PNG path (defaults to `snap.png` when rendering; unused by CPU-only modes).
        #[arg(long, conflicts_with = "matrix")]
        out: Option<PathBuf>,
        /// Output width in pixels. Defaults to the scene canvas width.
        #[arg(long, conflicts_with = "matrix")]
        width: Option<u32>,
        /// Output height in pixels. Defaults to the scene canvas height.
        #[arg(long, conflicts_with = "matrix")]
        height: Option<u32>,
        /// Audit UI across phone aspect ratios, font scale, banner safe area, and WCAG contrast.
        #[arg(long, conflicts_with_all = ["shots", "diff", "queries", "ascii", "dom", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        matrix: bool,
        /// Repeatable deterministic spatial assertion (`<a> <op> <b>` or `<name> <pred>`).
        #[arg(long = "query", value_name = "EXPR", conflicts_with_all = ["shots", "diff", "matrix", "ascii", "dom", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        queries: Vec<String>,
        /// Emit a CPU-only 40x24 ASCII layout map and legend.
        #[arg(long, conflicts_with_all = ["shots", "diff", "matrix", "queries", "dom", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        ascii: bool,
        /// Emit a CPU-only indexed semantic DOM list.
        #[arg(long, conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        dom: bool,
        /// Crop the rendered frame to `<widget>` or `x,y,w,h`.
        #[arg(long, value_name = "SPEC", conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "width", "height", "gif", "debug_overlay"])]
        crop: Option<String>,
        /// Compare two PNG files and report pixel delta, dirty bbox, and optional affected entities.
        #[arg(long, num_args = 2, value_names = ["A", "B"], conflicts_with_all = ["shots", "matrix", "queries", "ascii", "dom", "crop", "out", "width", "height", "gif", "debug_overlay"])]
        diff: Vec<PathBuf>,
        /// Exit 3 when the two PNGs differ, retaining the pixel report.
        #[arg(long, requires = "diff")]
        fail_on_change: bool,
        /// Fail with exit 3 if canonical simulation state differs from the JSON file.
        #[arg(long = "expect-state", value_name = "FILE", conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "crop", "filmstrip", "gif"])]
        expect_state: Option<PathBuf>,
        /// Assert `TextMsdf` entity text or UI widget/text label (`TARGET=EXPECTED`, repeatable).
        #[arg(long = "expect-text", value_name = "TARGET=EXPECTED", conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "crop", "filmstrip", "gif"])]
        expect_text: Vec<String>,
        /// Render multiple ticks into a single labelled contact-sheet PNG.
        #[arg(long, conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "crop", "expect_state", "gif"])]
        filmstrip: bool,
        /// Render multiple ticks into an animated GIF89a file.
        #[arg(long, conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "crop", "expect_state", "filmstrip"])]
        gif: bool,
        /// Frame delay in milliseconds for `--gif` (default 100, 10..=10000).
        #[arg(long = "delay-ms", requires = "gif")]
        delay_ms: Option<u32>,
        /// Composite debug outlines onto the capture (`bounds`, `colliders`, `ui`, `all`).
        #[arg(long = "debug-overlay", value_name = "LAYERS", conflicts_with_all = ["shots", "diff", "matrix", "queries", "ascii", "dom", "crop"])]
        debug_overlay: Option<String>,
        /// Number of frames to render with `--filmstrip` or `--gif` (default 8, 1..=32; explicit `--ticks` is authoritative when both are given).
        #[arg(long)]
        count: Option<usize>,
        /// Tick step between consecutive `--filmstrip` or `--gif` frames (default 6).
        #[arg(long, conflicts_with = "ticks")]
        step: Option<u64>,
        /// Explicit comma-separated tick list for `--filmstrip` or `--gif` (e.g. `0,10,20`).
        #[arg(long, value_name = "T0,T1,...")]
        ticks: Option<String>,
        /// Emit the full per-widget diagnostics instead of the summary.
        #[arg(long)]
        verbose: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Reuse the prebuilt host runner binary without invoking `cargo build`.
        #[arg(long = "no-build")]
        no_build: bool,
        /// Optional Cargo profile forwarded when delegating to a compiled host binary.
        #[arg(long)]
        profile: Option<String>,
        /// Pass `--no-default-features` when building a compiled host binary (ALSA-free Linux CI).
        #[arg(long = "no-audio")]
        no_audio: bool,
        /// Attach `ScriptPlugin` and run tick 0 / `on_init` before snapping (scripted projects).
        #[arg(long = "run-init")]
        run_init: bool,
    },
    /// Explain a CLI exit code (`0`–`5`) or structured error code.
    Explain {
        /// Exit code (`0`–`5`) or error code identifier.
        code: String,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Run the deterministic headless monkey fuzzer with delta-shrinking.
    Fuzz {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Number of 60 Hz ticks to fuzz.
        #[arg(long, default_value_t = 10_000)]
        ticks: u64,
        /// Deterministic RNG seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Consecutive ticks an open modal may stay open before failing (0 disables).
        #[arg(long = "max-modal-stall", default_value_t = 300)]
        max_modal_stall: u64,
        /// UTC date observed by the simulation (`YYYY-MM-DD`).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Write the shrunk repro `InputScript` JSON to this file.
        #[arg(long = "repro-out", value_name = "FILE")]
        repro_out: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the compact JSON cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Emit a compact, KV-cache-stable semantic scene graph (`<= 32 KB` JSON).
    Perceive {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Simulation tick to perceive.
        #[arg(long, default_value_t = 0)]
        tick: u64,
        /// Deterministic RNG seed override.
        #[arg(long)]
        seed: Option<u64>,
        /// JSON replay script with pointer events.
        #[arg(long)]
        input: Option<PathBuf>,
        /// UTC date observed by the simulation (`YYYY-MM-DD`).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass compact JSON cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Run a deterministic playtest oracle (`won | lost | stuck | running`).
    Playtest {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Optional JSON replay script with held or scripted input events.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Maximum 60 Hz ticks to simulate.
        #[arg(long, default_value_t = 600)]
        ticks: u64,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Consecutive ticks without movement (>= 1 px) before classifying `stuck`.
        #[arg(long = "stuck-window", default_value_t = 120)]
        stuck_window: u64,
        /// Explicit entity id, `#id`, or name to track for stuck detection.
        #[arg(long)]
        entity: Option<String>,
        /// Start the playtest oracle from a recorded replay tick or saved snapshot JSON.
        #[arg(long, value_name = "TICK|SNAPSHOT")]
        from: Option<String>,
        /// UTC date observed by the simulation (`YYYY-MM-DD`).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Diagnostic PNG output path written at the terminal or final tick.
        #[arg(long, default_value = "playtest.png")]
        out: PathBuf,
        /// Diagnostic PNG width in pixels (defaults to scene canvas width).
        #[arg(long)]
        width: Option<u32>,
        /// Diagnostic PNG height in pixels (defaults to scene canvas height).
        #[arg(long)]
        height: Option<u32>,
        /// Emit KV-cache-stable JSON.
        #[arg(long)]
        json: bool,
        /// Use semantic progress (with gameplay snapshot fallback) instead of spatial entity movement for non-spatial UI/card games.
        #[arg(long = "non-spatial")]
        non_spatial: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Unified numeric verification gate (or compound pipeline with `--spec`).
    Verify {
        /// Project directory or scene file (numeric gate mode).
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Pipeline spec JSON path (preserves legacy compound batch mode).
        #[arg(long, value_name = "FILE", conflicts_with_all = ["tick", "seed", "input", "date", "width", "height", "golden", "tolerance", "update", "hide_ui", "hide_gameplay", "expect_hash", "expect_log", "forbid_log"])]
        spec: Option<PathBuf>,
        /// Run all checks in memory without writing patched scenes or snapshots (requires `--spec`).
        #[arg(long = "dry-run", requires = "spec")]
        dry_run: bool,
        /// Tick to simulate before rendering.
        #[arg(long, default_value_t = 0)]
        tick: u64,
        /// Deterministic RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// JSON replay script with pointer events.
        #[arg(long)]
        input: Option<PathBuf>,
        /// UTC date observed by the simulation (`YYYY-MM-DD`).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Output width in pixels (defaults to scene canvas width).
        #[arg(long)]
        width: Option<u32>,
        /// Output height in pixels (defaults to scene canvas height).
        #[arg(long)]
        height: Option<u32>,
        /// Golden PNG path (defaults to `goldens/<scene>_t<tick>_<layer>.png`).
        #[arg(long, value_name = "FILE")]
        golden: Option<PathBuf>,
        /// Maximum allowed pixel difference percentage (0.0..=100.0).
        #[arg(long, default_value_t = 0.1)]
        tolerance: f64,
        /// Create or overwrite the golden PNG with the rendered frame.
        #[arg(long)]
        update: bool,
        /// Hide the UI layer so only gameplay pixels are verified.
        #[arg(long = "hide-ui", conflicts_with = "hide_gameplay")]
        hide_ui: bool,
        /// Hide gameplay layers so only UI pixels are verified.
        #[arg(long = "hide-gameplay", conflicts_with = "hide_ui")]
        hide_gameplay: bool,
        /// Expected 16-hex deterministic `state_hash` (exit 3 on mismatch).
        #[arg(long = "expect-hash", value_name = "HASH")]
        expect_hash: Option<String>,
        /// Expected 16-hex deterministic `audio_hash` (exit 3 on mismatch).
        #[arg(long = "expect-audio-hash", value_name = "HASH")]
        expect_audio_hash: Option<String>,
        /// Repeatable substring expected in captured logs/warnings (exit 3 if missing).
        #[arg(long = "expect-log", value_name = "SUBSTR")]
        expect_log: Vec<String>,
        /// Repeatable substring forbidden in captured logs/warnings (exit 3 if hit).
        #[arg(long = "forbid-log", value_name = "SUBSTR")]
        forbid_log: Vec<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass compact JSON cap or emit detailed per-step summary.
        #[arg(long)]
        verbose: bool,
    },
    /// Alias for `mp verify --spec <FILE>`.
    Batch {
        /// Pipeline spec JSON path.
        spec: PathBuf,
        /// Run all checks in memory without writing patched scenes or snapshots.
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Emit detailed per-step summary.
        #[arg(long)]
        verbose: bool,
    },
    /// Cross-OS Android artifact verifier (ELF 16 KB, ZIP, size, feature gating).
    #[command(name = "verify-artifacts")]
    VerifyArtifacts(Box<VerifyArtifactsArgs>),
    /// Cross-OS Android device verifier (ABI pre-check, launch, logcat, lock/unlock).
    #[command(name = "verify-device")]
    VerifyDevice(Box<VerifyDeviceArgs>),
    /// Run a game's built-in deterministic level solver across levels.
    #[command(name = "verify-levels")]
    VerifyLevels {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Only verify levels whose id contains this substring.
        #[arg(long)]
        filter: Option<String>,
        /// Maximum worker threads (default: parallelism clamped to 1..=8).
        #[arg(long)]
        jobs: Option<usize>,
        /// Emit machine-readable failure-only JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the compact JSON cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Generate deterministic assets (for example procedural SFX WAVs).
    Gen {
        #[command(subcommand)]
        kind: GenKind,
    },
    /// Open the interactive desktop preview, or serve a web bundle built with `mp build web` via `--port` / `--lan`.
    Preview {
        /// Draw a 9:20 phone frame around the content.
        #[arg(long)]
        phone_frame: bool,
        /// Debug overlays: safe-area, collisions, fps, ui (comma-separated).
        #[arg(long, value_delimiter = ',')]
        overlays: Vec<String>,
        /// WGSL file to load and hot reload.
        #[arg(long)]
        shader: Option<PathBuf>,
        /// Serve a built web bundle over HTTP on this port (default 8080 with `--lan`).
        #[arg(long)]
        port: Option<u16>,
        /// Opt into binding the web preview server to `0.0.0.0` for LAN access.
        #[arg(long)]
        lan: bool,
        /// Bind the web preview server to an explicit IP address.
        #[arg(long, conflicts_with = "lan")]
        bind: Option<std::net::IpAddr>,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Record deterministic gameplay input from the desktop preview.
    Record {
        /// Replay JSON written when the preview closes.
        #[arg(long, required = true)]
        out: PathBuf,
        /// Deterministic RNG seed (manifest default, then 42).
        #[arg(long)]
        seed: Option<u64>,
        /// UTC date observed during recording; defaults to 2026-01-01.
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// Draw a 9:20 phone frame around the content.
        #[arg(long)]
        phone_frame: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Measure reusable quad batching and headless rendering, or CPU physics steps.
    Bench {
        /// Run only the CPU physics benchmark (requires Cargo and a trusted engine checkout).
        #[arg(long, conflicts_with = "quads")]
        physics: bool,
        /// Number of quads emitted per frame.
        #[arg(long, default_value_t = 2000)]
        quads: usize,
        /// Number of frames to measure.
        #[arg(long, default_value_t = 600)]
        frames: u64,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Audit shippable project asset sizes against a target byte budget.
    Budget {
        /// Project directory to audit.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Built-in target ceiling preset (`custom`, `playable`, `web`, `android`).
        #[arg(long, value_enum, default_value_t = budget_command::BudgetPreset::Web)]
        preset: budget_command::BudgetPreset,
        /// Override total byte ceiling.
        #[arg(long = "max-bytes")]
        max_bytes: Option<u64>,
        /// Number of largest files to report (clamped 1..=50).
        #[arg(long, default_value_t = 10)]
        top: usize,
        /// Emit compact machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Compare two canonical state JSON dumps or two PNG images.
    Diff {
        /// Left-hand canonical state JSON or baseline PNG.
        a: PathBuf,
        /// Right-hand canonical state JSON or candidate PNG.
        b: PathBuf,
        /// Maximum differing paths to report (JSON mode).
        #[arg(long)]
        limit: Option<usize>,
        /// Optional visual diff PNG output path (PNG mode).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Per-channel tolerance 0..=255 (PNG mode).
        #[arg(long)]
        threshold: Option<u8>,
        /// Optional fail threshold percentage 0.0..=100.0 (PNG mode).
        #[arg(long = "max-diff-pct")]
        max_diff_pct: Option<f64>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Inspect or dry-run versioned save migrations.
    Save {
        #[command(subcommand)]
        command: SaveCommand,
    },
    /// Surgically edit a scene file with full validation.
    Scene {
        #[command(subcommand)]
        command: SceneCommand,
    },
    /// Inspect the scene schema without opening the full JSON Schema file.
    Schema {
        #[command(subcommand)]
        command: SchemaCommand,
    },
    /// Validate Luau scripts and optional strict `luau-analyze` typing.
    Script {
        #[command(subcommand)]
        command: ScriptCommand,
    },
    /// Run a long-lived JSON-line protocol server over stdio.
    Serve {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Optional explicit session directory for `session.lock` and state.
        #[arg(long = "session-dir", value_name = "DIR")]
        session_dir: Option<PathBuf>,
    },
    /// Check the Rust toolchain and the GPU.
    Doctor {
        /// Target project for --api-diff (also finds the project from a subdirectory).
        path: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
        /// Build/doctor WebAssembly prerequisites.
        #[arg(long)]
        web: bool,
        /// Measure cold and warm `mp new --template rust && mp check` timings.
        #[arg(long)]
        timing: bool,
        /// Validate and record an engine checkout as the fallback root
        /// (%LOCALAPPDATA%\MindPalace\engine-root.txt).
        #[arg(long = "record-engine-path")]
        record_engine_path: Option<PathBuf>,
        /// Read-only skill-pack drift report: compare the project-local pack
        /// and the engine checkout templates against this binary's pack.
        #[arg(long = "api-diff")]
        api_diff: bool,
        /// Repair the generated Android shell without replacing keystore or launcher icons.
        #[arg(long = "repair-shell")]
        repair_shell: bool,
        /// Report the shell changes without writing them.
        #[arg(long)]
        dry_run: bool,
        /// Allow replacing modified engine-managed files.
        #[arg(long)]
        force: bool,
    },
    /// Bake host assets into raw formats the Android runtime can load.
    Bake {
        #[command(subcommand)]
        command: BakeCommand,
    },
    /// Emit the KV-cache-stable CLI manifest, limits, digests, and error codes.
    Capabilities {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Search mp commands by phrase, or print help for a subcommand.
    Help {
        #[command(subcommand)]
        command: Option<HelpCommand>,
    },
    /// Build a platform artifact through the project-local platform shell.
    Build {
        #[command(subcommand)]
        command: BuildCommand,
    },
}

/// Save migration subcommands.
#[derive(Subcommand)]
enum SaveCommand {
    /// Inspect save slots and print the exact migration chain without writing.
    Migrate {
        /// Save file or directory corpus.
        path: PathBuf,
        /// Read-only inspection; writes nothing to disk.
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// Target save format version (defaults to highest known/seen version).
        #[arg(long)]
        target: Option<u32>,
        /// Optional declarative migrations JSON file (defaults to `<dir>/save_migrations.json`).
        #[arg(long, value_name = "FILE")]
        migrations: Option<PathBuf>,
        /// Emit KV-cache-stable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
}

/// Surgical scene-edit subcommands.
#[derive(Subcommand)]
enum SceneCommand {
    /// Set one target to a complete JSON value.
    ///
    /// Targets: `@scene[.field...]` (`"@scene background"` also aliases
    /// `canvas.background`), `<name|id|#id>[.id|.name|.field...]`, bare scene
    /// fields such as `canvas.width`, or a JSON pointer.
    Set {
        /// Project directory or scene file.
        path: PathBuf,
        /// Target name, effective id, `#id`, `@scene` field or pointer.
        target: String,
        /// Complete JSON replacement value.
        #[arg(allow_hyphen_values = true)]
        value: String,
        /// Abort with exit 5 if the current scene revision hash does not match.
        #[arg(long = "expect-rev", value_name = "REV")]
        expect_rev: Option<String>,
        /// Validate and report without writing.
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
        /// Write a parseable candidate even when schema or asset validation fails.
        #[arg(long = "allow-invalid")]
        allow_invalid: bool,
    },
    /// Apply an RFC 6902 patch (`add`/`remove`/`replace`/`test`).
    Patch {
        /// Project directory or scene file.
        path: PathBuf,
        /// JSON array of patch operations.
        #[arg(allow_hyphen_values = true)]
        patch: String,
        /// Abort with exit 5 if the current scene revision hash does not match.
        #[arg(long = "expect-rev", value_name = "REV")]
        expect_rev: Option<String>,
        /// Validate and report without writing.
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
        /// Write a parseable candidate even when schema or asset validation fails.
        #[arg(long = "allow-invalid")]
        allow_invalid: bool,
    },
    /// Audit scene entity, component, UI, and asset-reference counts.
    Stats {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Exit 3 if any referenced asset is missing or escapes the project root.
        #[arg(long = "strict-assets")]
        strict_assets: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 8 KB `--json` cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Generate typed Rust or Luau constants for scene entity and UI widget names.
    Codegen {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Target language (`rust` or `luau`).
        #[arg(long, value_enum, default_value_t = scene_command::CodegenLang::Rust)]
        lang: scene_command::CodegenLang,
        /// Write generated output atomically to this path instead of stdout.
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Restore the previous scene bytes from the single-step undo snapshot.
    Undo {
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Report what would be restored without writing.
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// Restore even if the scene changed after the snapshot was written.
        #[arg(long)]
        force: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
}

/// Scene-schema inspection subcommands.
#[derive(Subcommand)]
enum SchemaCommand {
    /// Print a compact field reference for Scene v1 (or Scene3d with `--3d`).
    Digest {
        /// Print the opt-in declarative Scene3d (`.scene3d.json`) digest.
        #[arg(long = "3d")]
        three_d: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Inspect a single component/enum definition directly from the schema.
    #[command(external_subcommand)]
    Component(Vec<String>),
}

/// Luau scripting check subcommands.
#[derive(Subcommand)]
enum ScriptCommand {
    /// Run built-in Stage 1 checks and optional/required `luau-analyze`.
    Check {
        /// Project directory or script path.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Fail with exit 4 when `luau-analyze` is not installed (also honors `MP_REQUIRE_LUAU_ANALYZER=1`).
        #[arg(long)]
        require: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Show all diagnostics and bypass the 32 KB `--json` cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Profile deterministic per-tick Luau instruction usage against the watchdog limit.
    Profile {
        /// Project directory, scene file, or `.luau` script path.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Number of fixed ticks to profile (`1..=10000`).
        #[arg(long, default_value_t = 60)]
        ticks: u64,
        /// Optional deterministic RNG seed override.
        #[arg(long)]
        seed: Option<u64>,
        /// Optional fixed date override (`YYYY-MM-DD`).
        #[arg(long)]
        date: Option<String>,
        /// Optional replay JSON input file.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Optional peak-tick instruction ceiling (exit 3 if exceeded).
        #[arg(long = "max-instructions")]
        max_instructions: Option<u32>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 8 KB `--json` cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Execute a standalone `.luau` script or project entry and print `mp.log` lines/errors.
    Run {
        /// `.luau` script file or project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Number of fixed ticks to execute (`0..=MAX_SIM_TICKS`).
        #[arg(long, default_value_t = 1)]
        ticks: u64,
        /// Deterministic RNG seed override.
        #[arg(long)]
        seed: Option<u64>,
        /// Optional replay JSON input file.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Maximum number of log lines to retain.
        #[arg(long = "logs-max")]
        logs_max: Option<usize>,
        /// Optional explicit scene JSON file.
        #[arg(long)]
        scene: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` cap.
        #[arg(long)]
        verbose: bool,
    },
}

#[derive(Subcommand)]
enum CheckpointAction {
    /// Save tracked scenes, scripts, goldens, and baseline hashes under `.mp/checkpoints/<id>/`.
    Save {
        /// Safe checkpoint identifier (ASCII `[A-Za-z0-9._-]`).
        id: String,
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Restore a saved checkpoint byte-for-byte.
    Restore {
        /// Saved checkpoint identifier.
        id: String,
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Diff current tracked files against a saved checkpoint.
    Diff {
        /// Saved checkpoint identifier.
        id: String,
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// List saved checkpoints.
    List {
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Delete a saved checkpoint under `.mp/checkpoints/<id>/`.
    Delete {
        /// Saved checkpoint identifier.
        id: String,
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Prune old checkpoints, keeping the newest `--keep <N>`.
    Prune {
        /// Number of newest checkpoints to keep.
        #[arg(long)]
        keep: usize,
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum McpSubcommand {
    /// Emit client configuration JSON/TOML for `claude`, `cursor`, `codex`, or `opencode`.
    Configure {
        /// Target MCP client.
        #[arg(value_enum)]
        client: mcp_command::McpClient,
        /// Print generated config without writing to disk.
        #[arg(long)]
        dry_run: bool,
        /// Project directory passed to `mp mcp`.
        #[arg(long)]
        project: Option<PathBuf>,
        /// Optional execution policy mode forwarded to `mp mcp --mode`.
        #[arg(long, value_enum)]
        mode: Option<mcp_command::McpMode>,
        /// Override output file path.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Emit machine-readable JSON wrapper.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum HelpCommand {
    /// Rank mp commands matching a phrase and return their skill-pack reference paths.
    Search {
        /// Search phrase (for example "atlas" or "android release").
        phrase: String,
        /// Maximum number of ranked results to return.
        #[arg(long, default_value_t = 5)]
        limit: usize,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Fall back to standard clap help for any subcommand path.
    #[command(external_subcommand)]
    Topic(Vec<String>),
}

/// Platform build subcommands.
#[derive(Subcommand)]
enum BuildCommand {
    /// Build the Android APK/AAB via the project-local `android/` Gradle shell.
    ///
    /// No flags builds the debug APK. `--apk` is implied when neither `--apk`
    /// nor `--aab` is given. `--aab` implies `--release`. Release APKs may
    /// target a single ABI; `--aab` requires `--abi all`. On a base (feature-
    /// disabled) arm64-v8a or `all` release build the arm64-v8a APK hard-fails
    /// with exit code 4 at >= 5,000,000 B (~4.77 MiB); an `x86_64`-only base
    /// APK is exempt. 16 KB ELF + zipalign checks always run on release
    /// builds. A release build with no release keystore also fails closed
    /// (exit 4) unless `--allow-debug-signing` is given.
    Android {
        /// ABI selection; --aab requires all.
        #[arg(long, value_enum, default_value = "all")]
        abi: build_inputs::Abi,
        /// Release build: enables minify, the 16 KB gates and the size gate.
        #[arg(long)]
        release: bool,
        /// Emit the APK (default when neither --apk nor --aab is given).
        #[arg(long)]
        apk: bool,
        /// Additionally emit the release AAB (implies --release).
        #[arg(long)]
        aab: bool,
        /// Sign a release build with the debug keystore when no release key is
        /// configured. Local checks only: such an artifact cannot be published.
        #[arg(long)]
        allow_debug_signing: bool,
        /// Cap Gradle heap at `1g` and set `CARGO_BUILD_JOBS=1` for constrained machines.
        #[arg(long = "low-memory")]
        low_memory: bool,
        /// Explicit Gradle JVM heap (`512m..=8g`), passed via `-Dorg.gradle.jvmargs=-Xmx<SIZE>`.
        #[arg(long = "gradle-heap", value_name = "SIZE")]
        gradle_heap: Option<String>,
        /// Comma-separated Cargo feature override; defaults to the manifest
        /// `[features]` table. Ad providers are mutually exclusive.
        #[arg(long)]
        features: Option<String>,
        /// Emit machine-readable JSON on stdout (Gradle output goes to stderr).
        #[arg(long)]
        json: bool,
        /// Project directory containing mindpalace.toml and android/.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Build an offline WebAssembly web bundle.
    Web {
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Cargo package name to build from a workspace containing a `cdylib` member.
        #[arg(short = 'p', long)]
        package: Option<String>,
        /// Output directory (defaults to `<project>/dist/web`; relative explicit paths resolve against cwd).
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        release: bool,
        /// Force the dev/debug profile even when `Cargo.toml` defines `[profile.web]`.
        #[arg(long)]
        debug: bool,
        /// Bundle HTML, JS glue, base64 `.wasm`, and assets into one deterministic `index.html`.
        #[arg(long = "single-file")]
        single_file: bool,
        /// Emit `.wasm`, JS glue, `mp_web.json`, and assets without generating `index.html`.
        #[arg(long = "no-shell", visible_alias = "wasm-only", conflicts_with_all = ["playable", "single_file"])]
        no_shell: bool,
        /// Playable-ad preset: enables `--single-file`, enforces a 5 MiB ceiling (or `--max-bytes`), `0` external URLs, and `0` WASI imports.
        #[arg(long)]
        playable: bool,
        /// Optional maximum byte ceiling for `--playable` (default `5,242,880`).
        #[arg(long = "max-bytes")]
        max_bytes: Option<u64>,
        /// Target web portal packaging wrapper (`none`, `itch`, `poki`, `crazygames`).
        #[arg(long, value_enum, default_value_t = web_build::PortalTarget::None)]
        portal: web_build::PortalTarget,
        /// Compress `.rgba` assets to `.rgba.gz` during multi-file web staging.
        #[arg(long = "compress-assets")]
        compress_assets: bool,
        /// Validate an existing staged web bundle directory (`mp_web.json`) without rebuilding.
        #[arg(long = "validate-only")]
        validate_only: bool,
        /// Override `max_ticks_per_frame` written to the generated `mp_web.json`.
        #[arg(long = "max-ticks-per-frame")]
        max_ticks_per_frame: Option<u32>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        verbose: bool,
    },
}

/// Host-only asset bakers. Android never runs these: it loads the raw output.
#[derive(Subcommand)]
enum BakeCommand {
    /// Bake a TTF/OTF into `.msdf.rgba`, `.msdf.json` and a host-only `.msdf.png`.
    Font {
        /// Input TTF or OTF file, or (with `--inspect`) a baked `.msdf.json` file.
        input: PathBuf,
        /// Output prefix without extension, e.g. `assets/font`. Required unless `--inspect`.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Inspect an existing `.msdf.json` + `.msdf.rgba` artifact without baking.
        #[arg(long)]
        inspect: bool,
        /// Fail with exit 3 if glyph count exceeds this ceiling.
        #[arg(long = "max-glyphs")]
        max_glyphs: Option<usize>,
        /// Fail with exit 3 if combined JSON+image byte size exceeds this ceiling.
        #[arg(long = "max-bytes")]
        max_bytes: Option<u64>,
        /// Em size in pixels.
        #[arg(long, default_value_t = 48.0)]
        size: f32,
        /// Distance-field range in pixels.
        #[arg(long = "px-range", default_value_t = 4.0)]
        px_range: f32,
        /// `ascii` for printable ASCII, or a literal string of characters.
        #[arg(long, default_value = "ascii")]
        charset: String,
        /// Optional Unicode preset (`ascii`, `latin1`, `cyrillic`, `arabic-forms`: glyph coverage only, no RTL bidi/shaping).
        #[arg(long)]
        preset: Option<String>,
        /// Relative or absolute UTF-8 text file whose unique characters are added to the charset.
        #[arg(long = "chars-file")]
        chars_file: Option<String>,
        /// Fail with exit 1 if any requested glyph is missing from the font.
        #[arg(long)]
        strict: bool,
        /// Emit machine-readable JSON on stdout, including missing glyphs.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Bake a PNG atlas into raw `.rgba` plus `.atlas.json`.
    Atlas {
        /// Input PNG file, directory of PNGs, or (with `--inspect`) a baked `.atlas.json` file.
        input: PathBuf,
        /// Output prefix without extension, e.g. `assets/ui`. Required unless `--inspect`.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Inspect an existing `.atlas.json` + `.rgba` artifact without baking.
        #[arg(long)]
        inspect: bool,
        /// Fail with exit 3 if sprite count exceeds this ceiling.
        #[arg(long = "max-sprites")]
        max_sprites: Option<usize>,
        /// Fail with exit 3 if combined JSON+image byte size exceeds this ceiling.
        #[arg(long = "max-bytes")]
        max_bytes: Option<u64>,
        /// Optional JSON map of frame name -> `{ "x", "y", "w", "h" }`.
        #[arg(long)]
        frames: Option<PathBuf>,
        /// Transparent ring outside the bleed, in pixels.
        #[arg(long, default_value_t = 2)]
        padding: u32,
        /// Edge-pixel bleed, in pixels.
        #[arg(long, default_value_t = 1)]
        extrude: u32,
        /// Largest atlas side, in pixels.
        #[arg(long = "max-size", default_value_t = 2048)]
        max_size: u32,
        /// Keep the atlas dimensions powers of two.
        #[arg(long)]
        pot: bool,
        /// Do not trim transparent sprite borders.
        #[arg(long = "no-trim")]
        no_trim: bool,
        /// Integer nearest-neighbor pixel upscale factor (`1..=8`).
        #[arg(long, default_value_t = 1)]
        scale: u32,
        /// Optional path to write a human-viewable PNG preview of the packed sheet.
        #[arg(long = "preview-png")]
        preview_png: Option<PathBuf>,
        /// Texture sampling filter metadata written into `.atlas.json` (`linear` or `nearest`).
        #[arg(long, default_value = "linear", value_parser = ["linear", "nearest"])]
        filter: String,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap and list every frame.
        #[arg(long)]
        verbose: bool,
    },
    /// Bake a glTF 2.0 `.glb`/`.gltf` into binary `MPM2` `.mesh` plus `.mesh.json`.
    Mesh {
        /// Input `.glb`, `.gltf`, or (with `--inspect`) `.mpm2`/`.mesh` file.
        input: PathBuf,
        /// Relative output path prefix (or `.mesh` path). Required unless `--inspect`.
        #[arg(long)]
        out: Option<String>,
        /// Inspect an existing `MPM2` binary without baking.
        #[arg(long)]
        inspect: bool,
        /// Fail with exit 3 if LOD 0 triangle count exceeds this ceiling.
        #[arg(long = "max-triangles")]
        max_triangles: Option<u32>,
        /// Fail with exit 3 if LOD 0 vertex count exceeds this ceiling.
        #[arg(long = "max-vertices")]
        max_vertices: Option<u32>,
        /// Emit full triangle/vertex/LOD/skin/morph/anim/texture budget stats.
        #[arg(long)]
        stats: bool,
        /// Maximum LOD levels to generate (`1..=4`).
        #[arg(long, default_value_t = 4)]
        lods: u8,
        /// Pack embedded base-color textures as KTX2/Basis.
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        ktx2: bool,
        /// Emit legacy uncompressed `MPM1` format instead of `MPM2`.
        #[arg(long)]
        legacy_mpm1: bool,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
    /// Flatten a Spine JSON (v3.8 & v4.x) skeleton into `.spine.baked.json`.
    Spine {
        /// Input Spine skeleton JSON file, or (with `--inspect`) a `.spine.baked.json` file.
        input: PathBuf,
        /// Relative output path (e.g. `assets/hero.spine.baked.json`). Required unless `--inspect`.
        #[arg(long)]
        out: Option<String>,
        /// Inspect an existing `.spine.baked.json` artifact without baking.
        #[arg(long)]
        inspect: bool,
        /// Fail with exit 3 if bone count exceeds this ceiling.
        #[arg(long = "max-bones")]
        max_bones: Option<usize>,
        /// Fail with exit 3 if slot count exceeds this ceiling.
        #[arg(long = "max-slots")]
        max_slots: Option<usize>,
        /// Fail with exit 3 if artifact byte size exceeds this ceiling.
        #[arg(long = "max-bytes")]
        max_bytes: Option<u64>,
        /// Sampling rate in frames per second (`1..=120`).
        #[arg(long, default_value_t = 60)]
        fps: u32,
        /// Uniform coordinate scale factor (`> 0`).
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
}

/// A command failure carrying the process exit code it maps to.
pub struct CliError {
    pub code: u8,
    pub message: String,
    pub report: Option<ValidationReport>,
    /// The command already printed the failure object on stdout.
    ///
    /// `main` is the single place that emits the *fallback* envelope; a command
    /// that printed its own richer object (a build report with artifacts, for
    /// example) marks the error so stdout never carries two JSON objects.
    pub json_emitted: bool,
}

impl std::fmt::Debug for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliError")
            .field("code", &self.code)
            .field("message", &self.message)
            .field("json_emitted", &self.json_emitted)
            .finish_non_exhaustive()
    }
}

impl CliError {
    /// Mark this error as already reported on stdout.
    #[must_use]
    pub fn reported(mut self) -> Self {
        self.json_emitted = true;
        self
    }

    /// Mark this error as already reported only when `reported` is true.
    ///
    /// Commands print their own richer failure object under `--json` but still
    /// need a text-mode `Err`, so the flag follows the same branch as the print.
    #[must_use]
    pub fn reported_if(self, reported: bool) -> Self {
        if reported { self.reported() } else { self }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_VALIDATION,
            message: message.into(),
            report: None,
            json_emitted: false,
        }
    }

    pub fn validation_with_report(message: impl Into<String>, report: ValidationReport) -> Self {
        Self {
            code: EXIT_VALIDATION,
            message: message.into(),
            report: Some(report),
            json_emitted: false,
        }
    }

    pub fn asset(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_ASSET,
            message: message.into(),
            report: None,
            json_emitted: false,
        }
    }

    pub fn toolchain(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_TOOLCHAIN,
            message: message.into(),
            report: None,
            json_emitted: false,
        }
    }

    pub fn divergence(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_DIVERGENCE,
            message: message.into(),
            report: None,
            json_emitted: false,
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_CONFLICT,
            message: message.into(),
            report: None,
            json_emitted: false,
        }
    }
}

fn absolute_path(path: &Path) -> Result<PathBuf, CliError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|error| {
                CliError::asset(format!("could not resolve {}: {error}", path.display()))
            })
    }
}

/// Forward a command to a game's statically compiled `mp_runner` binary.
fn run_compiled(
    root: &Path,
    package: &str,
    command: &str,
    args: Vec<String>,
) -> Result<u8, CliError> {
    let want_json = json_requested() || args.iter().any(|a| a == "--json");
    cargo::run(root, package, command, &args, want_json)
}

/// Forward a command to a compiled `mp_runner` binary with optional profile and `--no-audio`.
fn run_compiled_with_options(
    root: &Path,
    package: &str,
    command: &str,
    args: Vec<String>,
    profile: Option<&str>,
    no_audio: bool,
) -> Result<u8, CliError> {
    let want_json = json_requested() || args.iter().any(|a| a == "--json");
    cargo::run_with_options(root, package, command, &args, want_json, profile, no_audio)
}

/// Forward a command to a prebuilt `mp_runner` binary without invoking `cargo build`.
fn run_compiled_no_build(
    root: &Path,
    package: &str,
    command: &str,
    args: Vec<String>,
) -> Result<u8, CliError> {
    run_compiled_no_build_with_profile(root, package, command, args, None)
}

/// Forward a command to a prebuilt `mp_runner` binary without invoking `cargo build`.
fn run_compiled_no_build_with_profile(
    root: &Path,
    package: &str,
    command: &str,
    args: Vec<String>,
    profile: Option<&str>,
) -> Result<u8, CliError> {
    let want_json = json_requested() || args.iter().any(|a| a == "--json");
    cargo::run_no_build_with_profile(root, package, command, &args, want_json, profile)
}

fn main() -> ExitCode {
    if let Some(code) = doctor_gpu::worker_entry() {
        return code;
    }
    manifest::begin_command();
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            // Usage/parse errors are validation failures (exit 1), not clap's
            // default 2 which this CLI reserves for asset/IO failures.
            let code = match error.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => 0,
                _ => EXIT_VALIDATION,
            };
            if code != 0 && json_requested() {
                // Same envelope shape as every other failure, so an agent that
                // passed `--json` never has to special-case a usage error.
                print_json_with(
                    &json!({
                        "ok": false,
                        "exit_code": code,
                        "error": error.to_string().lines().next().unwrap_or("invalid arguments"),
                    }),
                    false,
                );
            } else {
                let _ = error.print();
            }
            return ExitCode::from(code);
        }
    };

    let result = match cli.command {
        Command::New {
            path,
            name,
            template,
            genre,
            orientation,
            canvas,
            json,
            verbose,
        } => cmd_new(
            &path,
            name,
            template.as_deref(),
            genre.as_deref(),
            orientation.as_deref(),
            canvas.as_deref(),
            cli.engine_path.as_deref(),
            json,
            verbose,
        ),
        Command::Validate {
            json,
            verbose,
            path,
        } => cmd_validate(&path, json, verbose),
        Command::Test {
            path,
            clippy,
            filter,
            release,
            json,
            verbose,
        } => test_command::run(&path, clippy, filter.as_deref(), release, json, verbose),
        Command::Check {
            path,
            ticks,
            seed,
            input,
            date,
            expect,
            expect_state,
            skip_snap,
            skip_matrix,
            skip_levels,
            no_audio,
            json,
            verbose,
        } => check_command::run(check_command::Options {
            path,
            ticks,
            seed,
            input,
            date,
            expect,
            expect_state,
            skip_snap,
            skip_matrix,
            skip_levels,
            no_audio,
            json,
            verbose,
        }),
        Command::Graph { command } => match command {
            GraphCommand::Build {
                path,
                out,
                check,
                expect_digest,
                strict,
                timings,
                json,
                verbose,
            } => graph_command::run_build(graph_command::GraphBuildOptions {
                path,
                out,
                check,
                expect_digest,
                strict,
                timings,
                json,
                verbose,
            }),
            GraphCommand::Status {
                path,
                out,
                json,
                verbose,
            } => graph_command::run_status(graph_command::GraphStatusOptions {
                path,
                out,
                json,
                verbose,
            }),
            GraphCommand::Query {
                path,
                op,
                symbol,
                kind,
                direction,
                depth,
                limit,
                max_bytes,
                scope,
                exclude_tests,
                include_ambiguous,
                out,
                allow_stale,
                json,
                verbose,
            } => graph_command::query::run_query(graph_command::query::GraphQueryOptions {
                path,
                op,
                symbol,
                kind,
                direction,
                depth,
                limit,
                max_bytes,
                scope,
                exclude_tests,
                include_ambiguous,
                out,
                allow_stale,
                json,
                verbose,
            }),
        },
        Command::Map {
            json,
            verbose,
            path,
        } => map_command::run(&path, json, verbose),
        Command::Mcp {
            path,
            tools,
            read_only,
            mode,
            subcommand,
        } => match subcommand {
            Some(McpSubcommand::Configure {
                client,
                dry_run,
                project,
                mode: cfg_mode,
                out,
                json,
            }) => mcp_command::run_configure(mcp_command::ConfigureOptions {
                client,
                dry_run,
                project: project.as_deref(),
                mode: cfg_mode,
                out: out.as_deref(),
                json_output: json,
            }),
            None => mcp_command::run(&path, tools, read_only, mode),
        },
        Command::Sim {
            ticks,
            seed,
            input,
            dump_state,
            visible_only,
            dump_targets,
            probe,
            storage_dir,
            storage_seed,
            dump_storage,
            expect,
            expect_state,
            until,
            timings,
            metrics,
            date,
            time,
            no_build,
            profile,
            no_audio,
            json,
            verbose,
            path,
        } => cmd_sim(
            &path,
            ticks,
            seed,
            input.as_deref(),
            dump_state.as_deref(),
            expect.as_deref(),
            expect_state.as_deref(),
            SimOutput {
                json,
                timings,
                visible_only,
                dump_targets,
                probe,
                storage_dir,
                storage_seed,
                dump_storage,
                metrics,
                until,
                date,
                time,
                no_build,
                profile,
                no_audio,
                verbose,
            },
        ),
        Command::Bisect {
            ticks,
            seed,
            input,
            baseline_seed,
            baseline_input,
            expect_state,
            date,
            json,
            verbose,
            path,
        } => bisect_command::run(bisect_command::Options {
            path,
            ticks,
            seed,
            input,
            baseline_seed,
            baseline_input,
            expect_state,
            date,
            json,
            verbose,
        }),
        Command::Rewind {
            at,
            window,
            step,
            seed,
            input,
            date,
            watch,
            snap_out,
            diff,
            json,
            verbose,
            path,
        } => rewind_command::run(rewind_command::Options {
            path,
            at,
            window,
            step,
            input,
            seed,
            date,
            watch,
            snap_out,
            diff: diff.and_then(|v| (v.len() == 2).then(|| (v[0], v[1]))),
            json,
            verbose,
        }),
        Command::Trace {
            entity,
            ticks,
            seed,
            input,
            date,
            json,
            verbose,
            path,
        } => trace_command::run(trace_command::Options {
            path,
            entity,
            ticks,
            seed,
            input,
            date,
            json,
            verbose,
        }),
        Command::Snap { diff, .. } if !diff.is_empty() && diff.len() != 2 => {
            Err(CliError::validation(
                "snap --diff requires exactly two PNG paths; specify --diff only once",
            ))
        }
        Command::Snap {
            scene,
            shots,
            tick,
            input,
            seed,
            date,
            out,
            width,
            height,
            matrix,
            queries,
            ascii,
            dom,
            crop,
            diff,
            fail_on_change,
            expect_state,
            expect_text,
            filmstrip,
            gif,
            delay_ms,
            debug_overlay,
            count,
            step,
            ticks,
            verbose,
            json,
            no_build,
            profile,
            no_audio,
            run_init,
        } => {
            let tick = tick.unwrap_or(0);
            if matrix && (out.is_some() || width.is_some() || height.is_some()) {
                Err(CliError::validation(
                    "snap --matrix cannot be combined with --out, --width or --height",
                ))
            } else if (count.is_some() || step.is_some() || ticks.is_some()) && !filmstrip && !gif {
                Err(CliError::validation(
                    "--count, --step, and --ticks require --filmstrip or --gif",
                ))
            } else if gif {
                match scene {
                    Some(scene) => snap_gif::run(snap_gif::GifOptions {
                        scene_path: &scene,
                        input: input.as_deref(),
                        seed,
                        date: date.as_deref(),
                        out: out.as_deref().unwrap_or_else(|| Path::new("snap.gif")),
                        width,
                        height,
                        count,
                        step,
                        ticks: ticks.as_deref(),
                        delay_ms,
                        debug_overlay: debug_overlay.as_deref(),
                        verbose,
                        json_output: json,
                    }),
                    None => Err(CliError::validation("snap --gif requires --scene FILE")),
                }
            } else if filmstrip {
                match scene {
                    Some(scene) => snap_filmstrip::run(snap_filmstrip::FilmstripOptions {
                        scene_path: &scene,
                        input: input.as_deref(),
                        seed,
                        date: date.as_deref(),
                        out: out.as_deref().unwrap_or_else(|| Path::new("filmstrip.png")),
                        width,
                        height,
                        count,
                        step,
                        ticks: ticks.as_deref(),
                        debug_overlay: debug_overlay.as_deref(),
                        no_build,
                        verbose,
                        json_output: json,
                    }),
                    None => Err(CliError::validation(
                        "snap --filmstrip requires --scene FILE",
                    )),
                }
            } else if let Some(spec) = shots {
                snap_shots::run_shots(
                    &spec,
                    scene.as_deref(),
                    seed,
                    date.as_deref(),
                    no_build,
                    profile.as_deref(),
                    no_audio,
                    verbose,
                    json,
                )
            } else if diff.len() == 2 {
                snap_diff::run_diff(snap_diff::DiffOptions {
                    a_path: &diff[0],
                    b_path: &diff[1],
                    fail_on_change,
                    scene_path: scene.as_deref(),
                    tick,
                    seed,
                    date: date.as_deref(),
                    verbose,
                    json_output: json,
                })
            } else if matrix {
                let (matrix_profile, cargo_profile) = match profile.as_deref() {
                    Some("desktop") => (Some("desktop"), None),
                    Some("mobile") => (Some("mobile"), None),
                    other => (None, other),
                };
                match scene {
                    Some(scene) => snap_matrix::run_matrix(snap_matrix::MatrixOptions {
                        scene_path: &scene,
                        tick,
                        input: input.as_deref(),
                        seed,
                        date: date.as_deref(),
                        matrix_profile,
                        cargo_profile,
                        no_build,
                        no_audio,
                        verbose,
                        json_output: json,
                    }),
                    None => Err(CliError::validation("snap --matrix requires --scene FILE")),
                }
            } else if !queries.is_empty() {
                match scene {
                    Some(scene) => snap_query::run_queries(
                        &scene,
                        tick,
                        seed,
                        date.as_deref(),
                        &queries,
                        verbose,
                        json,
                    ),
                    None => Err(CliError::validation("snap --query requires --scene FILE")),
                }
            } else if ascii || dom || crop.is_some() {
                match scene {
                    Some(scene) => {
                        snap_perception::run_perception(snap_perception::PerceptionOptions {
                            scene_path: &scene,
                            tick,
                            input: input.as_deref(),
                            seed,
                            date: date.as_deref(),
                            out: out.as_deref(),
                            width,
                            height,
                            ascii,
                            dom,
                            crop: crop.as_deref(),
                            no_build,
                            profile: profile.as_deref(),
                            no_audio,
                            verbose,
                            json_output: json,
                        })
                    }
                    None => Err(CliError::validation(
                        "snap --ascii/--dom/--crop requires --scene FILE",
                    )),
                }
            } else {
                let out = out.unwrap_or_else(|| PathBuf::from("snap.png"));
                let target_scene = match scene {
                    Some(scene) => Ok(scene),
                    None => project::resolve_scene(Path::new(".")),
                };
                match target_scene {
                    Ok(target_scene) => cmd_snap(
                        &target_scene,
                        tick,
                        input.as_deref(),
                        seed,
                        date.as_deref(),
                        &out,
                        width,
                        height,
                        expect_state.as_deref(),
                        &expect_text,
                        debug_overlay.as_deref(),
                        verbose,
                        json,
                        no_build,
                        profile.as_deref(),
                        no_audio,
                        run_init,
                    ),
                    Err(err) => Err(err),
                }
            }
        }
        Command::Budget {
            path,
            preset,
            max_bytes,
            top,
            json,
            verbose,
        } => budget_command::run(budget_command::BudgetOptions {
            dir: &path,
            preset,
            max_bytes,
            top,
            json_output: json,
            verbose,
        }),
        Command::Diff {
            a,
            b,
            limit,
            out,
            threshold,
            max_diff_pct,
            json,
            verbose,
        } => {
            let png_mode = out.is_some()
                || threshold.is_some()
                || max_diff_pct.is_some()
                || diff_command::looks_like_png(&a, &b);
            if png_mode {
                diff_command::run(diff_command::DiffPngOptions {
                    baseline: &a,
                    candidate: &b,
                    out: out.as_deref(),
                    threshold: threshold.unwrap_or(0),
                    max_diff_pct,
                    json_output: json,
                    verbose,
                })
            } else {
                diff::cmd_diff(&a, &b, json, limit, verbose)
            }
        }
        Command::Save { command } => match command {
            SaveCommand::Migrate {
                path,
                dry_run,
                target,
                migrations,
                json,
                verbose,
            } => save_command::run_migrate(
                &path,
                dry_run,
                target,
                migrations.as_deref(),
                json,
                verbose,
            ),
        },
        Command::Scene { command } => match command {
            SceneCommand::Set {
                path,
                target,
                value,
                expect_rev,
                dry_run,
                json,
                verbose,
                allow_invalid,
            } => scene_command::run_set(
                &path,
                &target,
                &value,
                expect_rev.as_deref(),
                dry_run,
                allow_invalid,
                json,
                verbose,
            ),
            SceneCommand::Patch {
                path,
                patch,
                expect_rev,
                dry_run,
                json,
                verbose,
                allow_invalid,
            } => scene_command::run_patch(
                &path,
                &patch,
                expect_rev.as_deref(),
                dry_run,
                allow_invalid,
                json,
                verbose,
            ),
            SceneCommand::Undo {
                path,
                dry_run,
                force,
                json,
                verbose,
            } => scene_command::run_undo(&path, dry_run, force, json, verbose),
            SceneCommand::Stats {
                path,
                strict_assets,
                json,
                verbose,
            } => scene_command::run_stats(&path, strict_assets, json, verbose),
            SceneCommand::Codegen {
                path,
                lang,
                out,
                json,
                verbose,
            } => scene_command::run_codegen(&path, lang, out.as_deref(), json, verbose),
        },
        Command::Schema { command } => match command {
            SchemaCommand::Digest {
                three_d,
                json,
                verbose,
            } => cmd_schema_digest(three_d, json, verbose),
            SchemaCommand::Component(args) => schema_component::run(&args),
        },
        Command::Script { command } => match command {
            ScriptCommand::Check {
                path,
                require,
                json,
                verbose,
            } => script_check::run_cli(&path, require, json, verbose),
            ScriptCommand::Profile {
                path,
                ticks,
                seed,
                date,
                input,
                max_instructions,
                json,
                verbose,
            } => script_profile::run(script_profile::ScriptProfileOptions {
                path,
                ticks,
                seed,
                date,
                input,
                max_instructions,
                json,
                verbose,
            }),
            ScriptCommand::Run {
                path,
                ticks,
                seed,
                input,
                logs_max,
                scene,
                json,
                verbose,
            } => script_run::run(script_run::ScriptRunOptions {
                path,
                ticks,
                seed,
                input,
                logs_max,
                scene,
                json,
                verbose,
            }),
        },
        Command::Serve { path, session_dir } => serve_command::run(&path, session_dir.as_deref()),
        Command::Checkpoint { action } => match action {
            CheckpointAction::Save { id, path, json } => {
                checkpoint_command::run_save(&id, &path, json)
            }
            CheckpointAction::Restore { id, path, json } => {
                checkpoint_command::run_restore(&id, &path, json)
            }
            CheckpointAction::Diff { id, path, json } => {
                checkpoint_command::run_diff(&id, &path, json)
            }
            CheckpointAction::List { path, json } => checkpoint_command::run_list(&path, json),
            CheckpointAction::Delete { id, path, json } => {
                checkpoint_command::run_delete(&id, &path, json)
            }
            CheckpointAction::Prune { keep, path, json } => {
                checkpoint_command::run_prune(keep, &path, json)
            }
        },
        Command::Explain { code, json } => explain_command::run(&code, json),
        Command::Fuzz {
            path,
            ticks,
            seed,
            max_modal_stall,
            date,
            repro_out,
            json,
            verbose,
        } => fuzz_command::run(fuzz_command::FuzzOptions {
            path: &path,
            ticks,
            seed,
            max_modal_stall,
            date: date.as_deref(),
            repro_out: repro_out.as_deref(),
            json_output: json,
            verbose,
        }),
        Command::Perceive {
            path,
            tick,
            seed,
            input,
            date,
            json,
            verbose,
        } => perceive_command::run(perceive_command::PerceiveOptions {
            path,
            tick,
            seed,
            input,
            date,
            json,
            verbose,
        }),
        Command::Playtest {
            path,
            input,
            ticks,
            seed,
            stuck_window,
            entity,
            from,
            date,
            out,
            width,
            height,
            json,
            non_spatial,
            verbose,
        } => playtest_command::run(playtest_command::PlaytestOptions {
            path: &path,
            input: input.as_deref(),
            ticks,
            seed,
            stuck_window,
            entity: entity.as_deref(),
            from: from.as_deref(),
            date: date.as_deref(),
            out: &out,
            width,
            height,
            json,
            non_spatial,
            verbose,
        }),
        Command::Verify {
            path,
            spec,
            dry_run,
            tick,
            seed,
            input,
            date,
            width,
            height,
            golden,
            tolerance,
            update,
            hide_ui,
            hide_gameplay,
            expect_hash,
            expect_audio_hash,
            expect_log,
            forbid_log,
            json,
            verbose,
        } => {
            if let Some(spec) = spec {
                batch_command::run(&spec, dry_run, json, verbose)
            } else {
                let layer_mode = if hide_ui {
                    verify_command::LayerMode::GameplayOnly
                } else if hide_gameplay {
                    verify_command::LayerMode::UiOnly
                } else {
                    verify_command::LayerMode::All
                };
                verify_command::run(verify_command::VerifyOptions {
                    path,
                    tick,
                    seed,
                    input,
                    date,
                    width,
                    height,
                    golden,
                    tolerance,
                    update,
                    layer_mode,
                    expect_hash,
                    expect_audio_hash,
                    expect_logs: expect_log,
                    forbid_logs: forbid_log,
                    json,
                    verbose,
                })
            }
        }
        Command::Batch {
            spec,
            dry_run,
            json,
            verbose,
        } => batch_command::run(&spec, dry_run, json, verbose),
        Command::VerifyArtifacts(a) => {
            verify_artifacts::run(&verify_artifacts::VerifyArtifactsOptions {
                path: a.path,
                apk: a.apk,
                aab: a.aab,
                so: a.so,
                symbols: a.symbols,
                expect_feature: a.expect_feature,
                skip_size_gate: a.skip_size_gate,
                strict: a.strict,
                max_bytes: a.max_bytes,
                require_abi: a.require_abi,
                allow_unsigned: a.allow_unsigned,
                require_signed: a.require_signed,
            })
            .map(|(report, code)| {
                if a.json {
                    print_json_with(&report, a.verbose);
                } else {
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                }
                code as u8
            })
        }
        Command::VerifyDevice(a) => verify_device::run(&verify_device::VerifyDeviceOptions {
            project: Some(a.path),
            apk: a.apk,
            package: a.package,
            activity: a.activity,
            serial: a.serial,
            wait_seconds: a.wait_seconds,
            lock_cycles: a.lock_cycles,
            skip_install: a.skip_install,
            expect_bridge: a.expect_bridge,
            test_back: a.test_back,
        })
        .map(|(report, code)| {
            if a.json {
                print_json_with(&report, a.verbose);
            } else {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            }
            code as u8
        }),
        Command::VerifyLevels {
            path,
            filter,
            jobs,
            json,
            verbose,
        } => verify_levels_command::run(verify_levels_command::VerifyLevelsOptions {
            path: &path,
            filter: filter.as_deref(),
            jobs,
            json_output: json,
            verbose,
        }),
        Command::Gen { kind } => match kind {
            GenKind::Sfx {
                path,
                preset,
                seed,
                out,
                json,
                verbose,
            } => gen_sfx_command::run(gen_sfx_command::GenSfxOptions {
                path,
                presets: preset,
                seed,
                out,
                json,
                verbose,
            }),
        },
        Command::Preview {
            phone_frame,
            overlays,
            shader,
            port,
            lan,
            bind,
            path,
        } => {
            if port.is_some() || lan || bind.is_some() {
                preview_server::serve_web_dir(
                    &path,
                    port.unwrap_or(preview_server::DEFAULT_PORT),
                    lan,
                    bind,
                )
            } else {
                cmd_preview(&path, phone_frame, &overlays, shader.as_deref())
            }
        }
        Command::Record {
            out,
            seed,
            date,
            phone_frame,
            path,
        } => cmd_record(&path, &out, seed, date.as_deref(), phone_frame),
        Command::Bench {
            physics,
            quads,
            frames,
            json,
            verbose,
        } => {
            if physics {
                bench_physics::run(cli.engine_path.as_deref(), frames, json, verbose)
            } else {
                cmd_bench(quads, frames, json, verbose)
            }
        }
        Command::Doctor {
            path,
            json,
            verbose,
            web,
            timing,
            record_engine_path,
            api_diff,
            repair_shell,
            dry_run,
            force,
        } => cmd_doctor(DoctorOptions {
            path: path.as_deref(),
            json_output: json,
            verbose,
            web,
            timing,
            record_engine_path: record_engine_path.as_deref(),
            api_diff,
            repair_shell,
            dry_run,
            force,
            engine_flag: cli.engine_path.as_deref(),
        }),
        Command::Bake { command } => cmd_bake(command),
        Command::Capabilities { json, verbose } => capabilities_command::run(json, verbose),
        Command::Install {
            path,
            apk,
            serial,
            launch,
            json,
        } => install_command::run(install_command::InstallOptions {
            project: path,
            apk,
            serial,
            launch,
            json,
        }),
        Command::Logcat {
            path,
            package,
            serial,
            lines,
            fatal_only,
            clear,
            json,
        } => logcat_command::run(logcat_command::LogcatOptions {
            project: path,
            package,
            serial,
            lines,
            fatal_only,
            clear,
            json,
        }),
        Command::Help { command } => {
            use clap::CommandFactory;
            match command {
                None => help_command::run_topic(Cli::command(), &[]),
                Some(HelpCommand::Search {
                    phrase,
                    limit,
                    json,
                    verbose,
                }) => help_command::run_search(&phrase, limit, json, verbose),
                Some(HelpCommand::Topic(topic)) => help_command::run_topic(Cli::command(), &topic),
            }
        }
        Command::Build { command } => match command {
            BuildCommand::Android {
                abi,
                release,
                apk,
                aab,
                allow_debug_signing,
                low_memory,
                gradle_heap,
                features,
                json,
                path,
            } => build::cmd_build_android(
                &path,
                build::AndroidBuildOptions {
                    abi,
                    release,
                    apk,
                    aab,
                    allow_debug_signing,
                    low_memory,
                    gradle_heap,
                    json,
                },
                features.as_deref(),
                cli.engine_path.as_deref(),
            ),
            BuildCommand::Web {
                path,
                package,
                out,
                release,
                debug,
                single_file,
                no_shell,
                playable,
                max_bytes,
                portal,
                compress_assets,
                validate_only,
                max_ticks_per_frame,
                json,
                verbose,
            } => web_build::cmd_build_web(web_build::WebBuildOptions {
                path: &path,
                package: package.as_deref(),
                out: out.as_deref(),
                release,
                debug,
                single_file,
                no_shell,
                playable,
                max_bytes,
                portal,
                compress_assets,
                validate_only,
                max_ticks_per_frame,
                json_output: json,
                verbose,
            }),
        },
    };

    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            if json_requested() {
                if !error.json_emitted {
                    let mut value = json!({
                        "ok": false,
                        "exit_code": error.code,
                        "error": error.message,
                    });
                    if let Some(report) = &error.report {
                        value["report"] = report_to_json(report);
                    }
                    print_json_with(&value, false);
                }
            } else {
                if let Some(report) = &error.report {
                    print_validation_text(report);
                }
                eprintln!("mp: {}", error.message);
            }
            ExitCode::from(error.code)
        }
    }
}

/// Whether the caller asked for JSON, ignoring anything after `--`.
///
/// `--json` is a plain boolean flag on every subcommand, so a literal scan is
/// exact; args after `--` are positional and never flags.
fn json_requested() -> bool {
    std::env::args_os()
        .skip(1)
        .take_while(|arg| arg.to_str() != Some("--"))
        .any(|arg| arg.to_str() == Some("--json"))
}

#[allow(clippy::too_many_arguments)]
fn cmd_new(
    path: &Path,
    name: Option<String>,
    template: Option<&str>,
    genre: Option<&str>,
    orientation: Option<&str>,
    canvas: Option<&str>,
    engine_flag: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let layout = new_project_layout::LayoutOptions {
        orientation: orientation
            .map(new_project_layout::Orientation::parse)
            .transpose()?,
        canvas: canvas.map(new_project_layout::parse_canvas).transpose()?,
    };
    let project_name = name.unwrap_or_else(|| {
        path.file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("game")
            .to_owned()
    });
    let report = new_project::scaffold_with_layout_options(
        path,
        &project_name,
        template,
        genre,
        engine_flag,
        layout,
    )?;
    if json_output {
        print_json_with(&report.to_json(path), verbose);
    } else {
        let project_dir = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        println!(
            "created {} (project `{}`, template `{}`)",
            path.display(),
            report.project,
            report.template
        );
        println!("project_dir:  {}", project_dir.display());
        println!(
            "entry_source: {}",
            project_dir.join(&report.entry_source).display()
        );
        println!(
            "scene_path:   {}",
            project_dir.join(manifest::DEFAULT_SCENE).display()
        );
        if report.template == "slice" {
            println!("next: mp verify {}", path.display());
        } else {
            println!("next: mp validate {}", path.display());
        }
    }
    Ok(0)
}

fn validate_material_shaders_gpu(
    scene: &mp_schema::Scene,
    scene_path: &Path,
    file: &str,
    report: &mut mp_schema::ValidationReport,
) {
    let mut shaders: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (i, entity) in scene.root_entities.iter().enumerate() {
        if let Some(mat) = &entity.components.material_2d
            && seen.insert(mat.shader.clone())
        {
            shaders.push((
                format!("$.root_entities[{i}].components.Material2d.shader"),
                mat.shader.clone(),
            ));
        }
    }
    if shaders.is_empty() {
        return;
    }
    let renderer = match mp_render_2d::HeadlessRenderer::new(4, 4) {
        Ok(r) => r,
        Err(err) => {
            report.warnings.push(mp_schema::ValidationError {
                file: file.to_owned(),
                path: "$".into(),
                code: "SHADER_GPU_CHECK_SKIPPED".into(),
                message: format!("skipped WGSL GPU validation: {err}"),
                hint: String::new(),
            });
            return;
        }
    };
    let root = mp_platform::assets::project_root(scene_path);
    let base = mp_platform::assets::absolute(scene_path.parent().unwrap_or_else(|| Path::new(".")));
    for (path, shader_ref) in shaders {
        let Ok(resolved) = mp_platform::assets::resolve_within(&root, &base, &shader_ref) else {
            continue;
        };
        let Ok(src) = std::fs::read_to_string(root.join(resolved)) else {
            continue;
        };
        if let Err(err) = mp_render_2d::validate_material_wgsl(renderer.backend(), &src) {
            report.error(
                file,
                path,
                "INVALID_SHADER",
                format!("WGSL compile failed for `{shader_ref}`: {err}"),
            );
        }
    }
}

#[derive(Subcommand)]
enum GenKind {
    /// Generate deterministic procedural 48 kHz PCM16 stereo SFX WAV files.
    Sfx {
        /// Project directory (defaults to `.`).
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Comma-separated presets (click, pop, chime, win, fail, slice, impact, ping, pluck).
        #[arg(long, value_delimiter = ',')]
        preset: Vec<String>,
        /// Deterministic generation seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Project-relative output directory.
        #[arg(long, default_value = "assets/sfx")]
        out: String,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
        /// Bypass the 32 KB `--json` stdout cap.
        #[arg(long)]
        verbose: bool,
    },
}

fn validation_success_json(mut output: Value, mut report: ValidationReport) -> Value {
    validate_hints::enrich(&mut report);
    if validate_hints::cap_for_json(&mut report) {
        output["truncated"] = json!(true);
    }
    if !report.warnings.is_empty() {
        output["warnings"] = json!(report.warnings);
    }
    output
}

#[test]
fn successful_validation_caps_warnings_only_above_limit() {
    let limit = validate_hints::MAX_JSON_ERRORS;
    for count in [0, limit, limit + 1] {
        let mut report = ValidationReport::default();
        for index in 0..count {
            report.warnings.push(mp_schema::ValidationError {
                code: "IGNORED_TRANSITIONS".into(),
                file: "main.scene.json".into(),
                path: format!("$.transitions[{index}]"),
                message: "ignored".into(),
                hint: String::new(),
            });
        }
        let output = validation_success_json(json!({"ok": true, "entities": 1}), report);
        assert_eq!(output["ok"], true);
        assert_eq!(output["entities"], 1);
        assert_eq!(
            output.get("truncated"),
            (count > limit).then_some(&Value::Bool(true))
        );
        if count == 0 {
            assert!(output.get("warnings").is_none());
        } else {
            assert_eq!(output["warnings"].as_array().unwrap().len(), limit);
            assert_eq!(output["warnings"][0]["path"], "$.transitions[0]");
        }
    }
}

fn validate_input_script(path: &Path, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", path.display())))?;
    let script: mp_runtime::InputScript = serde_json::from_str(&text).map_err(|e| {
        CliError::validation(format!("invalid input script {}: {e}", path.display()))
    })?;
    let unknown = script.unknown_actions();
    if unknown.is_empty() {
        if json_output {
            print_json_with(
                &json!({
                    "ok": true,
                    "file": path.display().to_string(),
                    "kind": "input_script",
                    "events": script.events.len(),
                    "held": script.held.len(),
                }),
                verbose,
            );
        } else {
            println!(
                "{}: valid input script ({} held)",
                path.display(),
                script.held.len()
            );
        }
        return Ok(0);
    }
    let msg = format!("unknown action(s) in held inputs: {}", unknown.join(", "));
    if json_output {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error_code": "UNKNOWN_ACTION",
                "file": path.display().to_string(),
                "error": msg,
                "unknown_actions": unknown,
            }),
            verbose,
        );
    } else {
        eprintln!("error [UNKNOWN_ACTION]: {msg}");
    }
    Ok(EXIT_VALIDATION)
}

fn cmd_validate(path: &Path, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    if let Err(err) = check_command::ensure_input_path_exists(path) {
        if json_output {
            print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": err.code,
                    "command": "validate",
                    "error": err.message,
                }),
                verbose,
            );
            return Err(err.reported_if(true));
        }
        return Err(err);
    }
    if path.is_file()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".input.json"))
    {
        return validate_input_script(path, json_output, verbose);
    }
    let scene_path = project::resolve_scene(path)?;
    let project_root = mp_platform::assets::project_root(&scene_path);
    if let Err(err) = manifest::Manifest::for_input(&scene_path)
        .and_then(|m| m.validate_scripting_cargo_feature(&project_root))
        .and_then(|()| host_settings::validate_project_host_settings(&project_root))
    {
        if json_output {
            print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": err.code,
                    "command": "validate",
                    "error": err.message,
                }),
                verbose,
            );
            return Err(err.reported_if(true));
        }
        return Err(err);
    }
    let text = std::fs::read_to_string(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let file = scene_path.display().to_string();
    if file.ends_with(".scene3d.json") {
        return match mp_schema::scene3d::validate_scene_3d(&file, &text) {
            Ok(scene) => {
                let root = mp_platform::assets::project_root(&scene_path);
                let base_dir = scene_path.parent().unwrap_or(&root);
                let mut asset_report = mp_schema::ValidationReport::default();
                for (i, entity) in scene.entities.iter().enumerate() {
                    for (field, src) in [
                        (
                            format!("entities[{i}].mesh.src"),
                            Some(entity.mesh.src.as_str()),
                        ),
                        (
                            format!("entities[{i}].mesh.texture"),
                            entity.mesh.texture.as_deref(),
                        ),
                    ] {
                        if let Some(reference) = src {
                            let ok =
                                mp_platform::assets::resolve_within(&root, base_dir, reference)
                                    .map(|rel| root.join(rel).is_file())
                                    .unwrap_or(false);
                            if !ok {
                                asset_report.errors.push(mp_schema::ValidationError {
                                    code: "MISSING_ASSET".to_owned(),
                                    file: file.clone(),
                                    path: field,
                                    message: format!("referenced 3D asset not found: {reference}"),
                                    hint: "run `mp bake mesh` or check the relative asset path"
                                        .to_owned(),
                                });
                            }
                        }
                    }
                }
                if !asset_report.errors.is_empty() {
                    validate_hints::enrich_missing_assets(&mut asset_report, &scene_path);
                    if json_output {
                        validate_hints::enrich(&mut asset_report);
                        let truncated = validate_hints::cap_for_json(&mut asset_report);
                        print_json_with(
                            &json!({
                                "ok": false,
                                "exit_code": EXIT_VALIDATION,
                                "error": "validation failed",
                                "file": file,
                                "errors": asset_report.errors,
                                "warnings": asset_report.warnings,
                                "truncated": truncated,
                            }),
                            verbose,
                        );
                    } else {
                        print_validation_text(&asset_report);
                        eprintln!("{file}: {} error(s)", asset_report.errors.len());
                    }
                    return Ok(EXIT_VALIDATION);
                }
                if json_output {
                    let output = json!({
                        "ok": true,
                        "file": file,
                        "rev": scene_command::scene_rev(text.as_bytes()),
                        "version": scene.version,
                        "entities": scene.entities.len(),
                        "warnings": [],
                    });
                    print_json_with(&validation_success_json(output, asset_report), verbose);
                } else {
                    println!(
                        "{file}: valid scene3d v{} ({} entities)",
                        scene.version,
                        scene.entities.len()
                    );
                }
                Ok(0)
            }
            Err(mut report) => {
                if json_output {
                    validate_hints::enrich(&mut report);
                    let truncated = validate_hints::cap_for_json(&mut report);
                    print_json_with(
                        &json!({
                            "ok": false,
                            "exit_code": EXIT_VALIDATION,
                            "error": "validation failed",
                            "file": file,
                            "errors": report.errors,
                            "warnings": report.warnings,
                            "truncated": truncated,
                        }),
                        verbose,
                    );
                } else {
                    print_validation_text(&report);
                    eprintln!("{file}: {} error(s)", report.errors.len());
                }
                Ok(EXIT_VALIDATION)
            }
        };
    }

    match mp_schema::validate_scene_with_warnings(&file, &text) {
        Ok((scene, mut schema_warnings)) => {
            // Schema is valid; now verify every referenced atlas/font asset.
            let mut asset_report = mp_tools::validate_scene_assets(&scene, &scene_path);
            if !schema_warnings.is_empty() {
                schema_warnings.append(&mut asset_report.warnings);
                asset_report.warnings = schema_warnings;
            }
            mp_runtime::fx::append_transition_warnings(&file, &scene, &mut asset_report);
            validate_project::validate_ui_glyph_coverage(
                &file,
                &scene,
                &scene_path,
                &mut asset_report,
            );
            validate_hints::append_ui_font_warning(&file, &scene, &scene_path, &mut asset_report);
            if let Ok(settings) = manifest::Manifest::for_input(&scene_path)
                && !settings.validation.required_entities.is_empty()
            {
                let mut present: std::collections::BTreeSet<&str> =
                    std::collections::BTreeSet::new();
                for entity in &scene.root_entities {
                    if let Some(name) = entity.name.as_deref() {
                        present.insert(name);
                    }
                }
                for req in &settings.validation.required_entities {
                    if !present.contains(req.as_str()) {
                        asset_report.errors.push(mp_schema::ValidationError {
                            code: "MISSING_REQUIRED_ENTITY".to_owned(),
                            file: file.clone(),
                            path: "$.root_entities".to_owned(),
                            message: format!(
                                "required entity `{req}` from [validation].required_entities is missing"
                            ),
                            hint: format!(
                                "add an entity named `{req}` to root_entities or update mindpalace.toml"
                            ),
                        });
                    }
                }
            }
            if asset_report.errors.is_empty() {
                validate_material_shaders_gpu(&scene, &scene_path, &file, &mut asset_report);
            }
            if !asset_report.errors.is_empty() {
                validate_hints::enrich_missing_assets(&mut asset_report, &scene_path);
                if json_output {
                    validate_hints::enrich(&mut asset_report);
                    let truncated = validate_hints::cap_for_json(&mut asset_report);
                    print_json_with(
                        &json!({
                            "ok": false,"exit_code":EXIT_VALIDATION,"error":"validation failed",
                            "file": file,
                            "errors": asset_report.errors,
                            "warnings": asset_report.warnings,
                            "truncated": truncated,
                        }),
                        verbose,
                    );
                } else {
                    print_validation_text(&asset_report);
                    eprintln!("{file}: {} asset error(s)", asset_report.errors.len());
                }
                return Ok(EXIT_VALIDATION);
            }

            if path.is_dir() {
                let primary_canon = std::fs::canonicalize(&scene_path).ok();
                let mut secondary_results = Vec::new();
                for candidate in validate_project::discover_project_scenes(&project_root) {
                    if std::fs::canonicalize(&candidate).ok() == primary_canon {
                        continue;
                    }
                    let check =
                        validate_project::validate_secondary_scene(&candidate, &project_root);
                    for err in check.report.errors {
                        asset_report.errors.push(err);
                    }
                    for warn in check.report.warnings {
                        asset_report.warnings.push(warn);
                    }
                    secondary_results.push(check.file);
                }
                if !asset_report.errors.is_empty() {
                    validate_hints::enrich_missing_assets(&mut asset_report, &scene_path);
                    if json_output {
                        validate_hints::enrich(&mut asset_report);
                        let truncated = validate_hints::cap_for_json(&mut asset_report);
                        print_json_with(
                            &json!({
                                "ok": false,
                                "exit_code": EXIT_VALIDATION,
                                "error": "validation failed",
                                "file": file,
                                "errors": asset_report.errors,
                                "warnings": asset_report.warnings,
                                "truncated": truncated,
                            }),
                            verbose,
                        );
                    } else {
                        print_validation_text(&asset_report);
                        eprintln!("{file}: {} validation error(s)", asset_report.errors.len());
                    }
                    return Ok(EXIT_VALIDATION);
                }
                if json_output {
                    let mut output = json!({
                        "ok": true,
                        "file": file,
                        "rev": scene_command::scene_rev(text.as_bytes()),
                        "version": scene.version,
                        "entities": scene.root_entities.len(),
                        "canvas": {
                            "width": scene.canvas.width,
                            "height": scene.canvas.height,
                        },
                    });
                    if !secondary_results.is_empty() {
                        output["secondary_scenes"] = json!(secondary_results);
                    }
                    print_json_with(&validation_success_json(output, asset_report), verbose);
                } else {
                    print_validation_text(&asset_report);
                    if secondary_results.is_empty() {
                        println!(
                            "{file}: ok ({} entities, {}x{})",
                            scene.root_entities.len(),
                            scene.canvas.width,
                            scene.canvas.height
                        );
                    } else {
                        println!(
                            "{file}: ok ({} entities, {}x{}, +{} secondary scene(s))",
                            scene.root_entities.len(),
                            scene.canvas.width,
                            scene.canvas.height,
                            secondary_results.len()
                        );
                    }
                }
                return Ok(0);
            }

            if json_output {
                let output = json!({
                    "ok": true,
                    "file": file,
                    "rev": scene_command::scene_rev(text.as_bytes()),
                    "version": scene.version,
                    "entities": scene.root_entities.len(),
                    "canvas": {
                        "width": scene.canvas.width,
                        "height": scene.canvas.height,
                    },
                });
                print_json_with(&validation_success_json(output, asset_report), verbose);
            } else {
                print_validation_text(&asset_report);
                println!(
                    "{file}: ok ({} entities, {}x{})",
                    scene.root_entities.len(),
                    scene.canvas.width,
                    scene.canvas.height
                );
            }
            Ok(0)
        }
        Err(mut report) => {
            if report.errors.iter().any(|e| e.code == "UNKNOWN_FIELD") {
                let root = mp_platform::assets::project_root(&scene_path);
                for skew in version_skew::check_project_version_skew(&root) {
                    report.warnings.push(mp_schema::ValidationError {
                        code: "VERSION_SKEW".to_owned(),
                        file: file.clone(),
                        path: "$".to_owned(),
                        message: skew,
                        hint: "align the installed `mp` CLI version with your project's `mindpalace-*` crates".to_owned(),
                    });
                }
            }
            if json_output {
                validate_hints::enrich(&mut report);
                let truncated = validate_hints::cap_for_json(&mut report);
                print_json_with(
                    &json!({
                        "ok": false,"exit_code":EXIT_VALIDATION,"error":"validation failed",
                        "file": file,
                        "errors": report.errors,
                        "warnings": report.warnings,
                        "truncated": truncated,
                    }),
                    verbose,
                );
            } else {
                print_validation_text(&report);
                eprintln!("{file}: {} error(s)", report.errors.len());
            }
            Ok(EXIT_VALIDATION)
        }
    }
}

/// How `mp sim` renders its report.
struct SimOutput {
    json: bool,
    timings: bool,
    visible_only: bool,
    dump_targets: bool,
    probe: bool,
    storage_dir: Option<PathBuf>,
    storage_seed: Vec<String>,
    dump_storage: bool,
    /// Optional deterministic per-frame metrics format (`json`, `jsonl`, `csv`).
    metrics: Option<String>,
    /// Optional early-stop predicate (`<entity>.<Component>.<field>==<value>`).
    until: Option<String>,
    /// Raw `--date`; `None` means the reproducible 2026-01-01 default.
    date: Option<String>,
    time: Option<i64>,
    /// Reuse a prebuilt host runner binary without invoking `cargo build`.
    no_build: bool,
    /// Optional Cargo profile forwarded when delegating to a compiled host binary.
    profile: Option<String>,
    /// Pass `--no-default-features` when building a compiled host binary.
    no_audio: bool,
    /// Bypass the 32 KB `--json` stdout cap.
    verbose: bool,
}

/// Resolve `--date` into the date the simulation observes.
fn sim_date(
    cli_date: Option<&str>,
    replay_date: Option<&str>,
    manifest_date: Option<&str>,
) -> Result<(i32, u32, u32), CliError> {
    diagnostic::parse_date(cli_date.or(replay_date).or(manifest_date))
}

#[allow(clippy::too_many_arguments)] // one parameter per flag keeps the CLI 1:1
fn cmd_sim(
    path: &Path,
    ticks: u64,
    seed: Option<u64>,
    input: Option<&Path>,
    dump_state: Option<&Path>,
    expect: Option<&str>,
    expect_state: Option<&Path>,
    output: SimOutput,
) -> Result<u8, CliError> {
    if let Err(err) = check_command::ensure_input_path_exists(path) {
        if output.json {
            print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": err.code,
                    "command": "sim",
                    "error": err.message,
                }),
                output.verbose,
            );
            return Err(err.reported_if(true));
        }
        return Err(err);
    }
    let settings = manifest::Manifest::for_input(path)?;
    if ticks > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--ticks {ticks} exceeds maximum of {} ticks",
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    let json_output = output.json;
    let timings = output.timings;
    let verbose = output.verbose;
    let script = input.map(diagnostic::read_input_script).transpose()?;
    let until_pred = output
        .until
        .as_deref()
        .map(sim_until::UntilPredicate::parse)
        .transpose()?;
    let seed = mp_tools::launch_defaults::effective_seed(
        seed.or_else(|| script.as_ref().and_then(|script| script.seed)),
        settings.sim.as_ref(),
    );
    let date = if output.time.is_some() {
        (2026, 1, 1)
    } else {
        sim_date(
            output.date.as_deref(),
            script.as_ref().and_then(|script| script.date.as_deref()),
            settings
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref()),
        )?
    };
    if let Some((root, package)) = project::compiled_runner(path) {
        let mut args = Vec::new();
        if path.is_file() {
            args.extend([
                "--scene".to_owned(),
                absolute_path(path)?.display().to_string(),
            ]);
        } else {
            args.extend([
                "--path".to_owned(),
                absolute_path(path)?.display().to_string(),
            ]);
        }
        args.extend([
            "--ticks".to_owned(),
            ticks.to_string(),
            "--seed".to_owned(),
            seed.to_string(),
        ]);
        if let Some(time) = output.time {
            args.extend(["--time".to_owned(), time.to_string()]);
        } else {
            args.extend([
                "--date".to_owned(),
                mp_runtime::calendar::format_utc_date(date),
            ]);
        }
        if let Some(input) = input {
            args.extend([
                "--input".to_owned(),
                absolute_path(input)?.display().to_string(),
            ]);
        }
        if let Some(dump) = dump_state {
            args.extend([
                "--dump-state".to_owned(),
                absolute_path(dump)?.display().to_string(),
            ]);
            if output.visible_only {
                args.push("--visible-only".to_owned());
            }
        }
        if let Some(expect) = expect {
            args.extend(["--expect".to_owned(), expect.to_owned()]);
        }
        if let Some(until) = output.until.as_deref() {
            args.extend(["--until".to_owned(), until.to_owned()]);
        }
        if let Some(state) = expect_state {
            args.extend([
                "--expect-state".to_owned(),
                absolute_path(state)?.display().to_string(),
            ]);
        }
        if let Some(metrics) = output.metrics.as_deref() {
            args.extend(["--metrics".to_owned(), metrics.to_owned()]);
        }
        if timings {
            args.push("--timings".to_owned());
        }
        if output.dump_targets {
            args.push("--dump-targets".to_owned());
        }
        if output.probe {
            args.push("--probe".to_owned());
        }
        if let Some(dir) = output.storage_dir.as_deref() {
            args.extend([
                "--storage-dir".to_owned(),
                absolute_path(dir)?.display().to_string(),
            ]);
        }
        for seed_entry in &output.storage_seed {
            args.extend(["--storage-seed".to_owned(), seed_entry.clone()]);
        }
        if output.dump_storage {
            args.push("--dump-storage".to_owned());
        }
        if json_output {
            args.push("--json".to_owned());
        }
        if verbose {
            args.push("--verbose".to_owned());
        }
        if output.no_build {
            return run_compiled_no_build_with_profile(
                &root,
                &package,
                "sim",
                args,
                output.profile.as_deref(),
            );
        }
        return run_compiled_with_options(
            &root,
            &package,
            "sim",
            args,
            output.profile.as_deref(),
            output.no_audio,
        );
    }
    let scene_path = project::resolve_scene(path)?;
    let scene = match project::load_scene(&scene_path) {
        Ok(scene) => scene,
        Err(error) => {
            if json_output && let Some(report) = &error.report {
                print_json(&json!({
                    "ok": false,"exit_code":EXIT_VALIDATION,"error":"validation failed",
                    "file": scene_path.display().to_string(),
                    "errors": report.errors,
                    "warnings": report.warnings,
                }));
                return Ok(EXIT_VALIDATION);
            }
            return Err(error);
        }
    };

    let started = Instant::now();
    let mut app = mp_runtime::GameApp::from_scene_with_source(
        scene,
        seed,
        Arc::new(FsAssetSource::new(mp_platform::assets::project_root(
            &scene_path,
        ))),
        scene_path.clone(),
    )
    .map_err(|error| CliError::validation(error.to_string()))?;
    let metrics_format = output
        .metrics
        .as_deref()
        .map(mp_tools::sim_metrics::MetricsFormat::parse)
        .transpose()
        .map_err(CliError::validation)?;
    let storage_seeds = sim_storage::parse_seeds(&output.storage_seed)?;
    // Simulation never reads the wall clock: a daily seed must replay.
    app.set_headless(true);
    app.set_utc_date_override(Some(date));
    app.set_utc_timestamp_override(output.time);
    sim_storage::load_into_app(&mut app, output.storage_dir.as_deref(), &storage_seeds)?;
    let mut stopped_early = false;
    let mut matched_tick: Option<u64> = None;
    let mut step_samples_ms: Vec<f64> = if timings {
        Vec::with_capacity(ticks.min(4096) as usize)
    } else {
        Vec::new()
    };
    let metrics_rows = if metrics_format.is_some() {
        Some(collect_sim_metrics(
            &mut app,
            script,
            ticks,
            timings.then_some(&mut step_samples_ms),
        ))
    } else if let Some(pred) = &until_pred {
        let mut replay = mp_runtime::replay::Replay::new(&mut app, script);
        for _ in 0..ticks {
            let t0 = timings.then(Instant::now);
            replay.step(&mut app);
            if let Some(t0) = t0 {
                step_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            if pred.matches(&app.snapshot()) {
                stopped_early = true;
                matched_tick = Some(app.tick());
                break;
            }
        }
        None
    } else if timings {
        let mut replay = mp_runtime::replay::Replay::new(&mut app, script);
        for _ in 0..ticks {
            let t0 = Instant::now();
            replay.step(&mut app);
            step_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        None
    } else {
        diagnostic::run_replay(&mut app, script, ticks);
        None
    };
    sim_storage::drain_and_persist(&mut app, output.storage_dir.as_deref())?;
    let snapshot = app.snapshot();
    let canonical = app.canonical_state_string();
    let elapsed = started.elapsed();

    if let Some(dump_path) = dump_state {
        let dumped = app.dump_state_string(output.visible_only);
        headless_env::write_atomic(dump_path, dumped.as_bytes())?;
    }

    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    // Human output first: it always shows the measured wall clock.
    if !json_output {
        if let (Some(fmt), Some(rows)) = (metrics_format, metrics_rows.as_deref()) {
            match fmt {
                mp_tools::sim_metrics::MetricsFormat::Jsonl => {
                    print!("{}", mp_tools::sim_metrics::format_jsonl(rows));
                }
                mp_tools::sim_metrics::MetricsFormat::Csv => {
                    print!("{}", mp_tools::sim_metrics::format_csv(rows));
                }
                mp_tools::sim_metrics::MetricsFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&mp_tools::sim_metrics::to_json_value(rows))
                            .expect("metrics serialize")
                    );
                }
            }
        } else {
            println!("tick        {}", snapshot.tick);
            println!("entities    {}", snapshot.entities.len());
            println!("state_hash  {}", snapshot.state_hash);
            println!("elapsed     {elapsed_ms:.3} ms");
            if settings.features.scripting {
                println!(
                    "note        scripting is enabled; built-in mp sim runs data-only without Luau — use mp script profile or built host for script verification"
                );
            }
        }
    }

    // `--expect` is evaluated *before* any success JSON is emitted, so exit 3
    // never reports `"ok": true`.
    if let Some(expected) = expect
        && !expected.eq_ignore_ascii_case(&snapshot.state_hash)
    {
        let message = format!(
            "state_hash {} does not match expected {}",
            snapshot.state_hash, expected
        );
        if json_output {
            print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                    "file": scene_path.display().to_string(),
                    "tick": snapshot.tick,
                    "expected": expected,
                    "actual": snapshot.state_hash.clone(),
                    "state_hash": snapshot.state_hash,
                    "error": message,
                }),
                verbose,
            );
        }
        return Err(CliError::divergence(message).reported_if(json_output));
    }

    // `--expect-state` compares the canonical dump itself and reports only the
    // first differing path, so the agent never reads two 26–70 KB dumps.
    if let Some(state_path) = expect_state {
        let expected_text = std::fs::read_to_string(state_path).map_err(|error| {
            CliError::asset(format!(
                "could not read expected state {}: {error}",
                state_path.display()
            ))
        })?;
        let diff = mp_runtime::state_diff::diff_state_json(
            &expected_text,
            &canonical,
            mp_runtime::state_diff::DEFAULT_DIFF_LIMIT,
        )
        .map_err(|error| {
            CliError::validation(format!(
                "could not parse expected state {}: {error}",
                state_path.display()
            ))
        })?;
        if !diff.is_empty() {
            let first = diff.first.first();
            let path_text = first.map(|entry| entry.path.clone()).unwrap_or_default();
            let message = format!(
                "state differs from {} at {} ({} differences)",
                state_path.display(),
                if path_text.is_empty() {
                    "<root>"
                } else {
                    &path_text
                },
                diff.total
            );
            if json_output {
                let mut value = json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                    "file": scene_path.display().to_string(),
                    "tick": snapshot.tick,
                    "state_hash": snapshot.state_hash,
                    "total_diffs": diff.total,
                    "first_diff_path": path_text,
                    "truncated": diff.truncated,
                    "error": message,
                });
                if let Some(entry) = first {
                    value["expected"] = entry.expected.clone();
                    value["actual"] = entry.actual.clone();
                }
                print_json_with(&value, verbose);
            }
            return Err(CliError::divergence(message).reported_if(json_output));
        }
    }

    if json_output {
        let mut value = json!({
            "ok": true,
            "file": scene_path.display().to_string(),
            "tick": snapshot.tick,
            "time_seconds": snapshot.time_seconds,
            "state_hash": snapshot.state_hash,
            "entities": snapshot.entities.len(),
            "seed": seed,
            "utc_date": mp_runtime::calendar::format_utc_date(app.utc_date()),
            "day_index": app.utc_day_index(),
        });
        if settings.features.scripting {
            value["note"] = json!(
                "scripting is enabled; built-in mp sim runs data-only without Luau — use mp script profile or built host for script verification"
            );
        }
        // Wall-clock timing is opt-in so two identical `mp sim --json` runs
        // produce byte-identical stdout.
        let dropped = app.dropped_colliders();
        if dropped != 0 {
            value["dropped_colliders"] = json!(dropped);
        }
        if let (Some(fmt), Some(rows)) = (metrics_format, metrics_rows.as_deref()) {
            value["metrics_format"] = json!(fmt.as_str());
            value["metrics"] = mp_tools::sim_metrics::to_json_value(rows);
        }
        if stopped_early {
            value["stopped_early"] = json!(true);
            value["matched_tick"] = json!(matched_tick);
        }
        if output.dump_targets {
            value["targets"] = sim_targets::dump_targets_json(app.scene(), &snapshot);
        }
        if output.probe {
            value["probe"] = json!({});
        }
        if output.dump_storage {
            value["storage"] = sim_storage::dump_json(&app);
        }
        if timings {
            value["elapsed_ms"] = json!((elapsed_ms * 1000.0).round() / 1000.0);
            let (p50, p95, p99) = check_command::budget::percentiles(&mut step_samples_ms);
            value["step_p50_ms"] = json!((p50 * 1000.0).round() / 1000.0);
            value["step_p95_ms"] = json!((p95 * 1000.0).round() / 1000.0);
            value["step_p99_ms"] = json!((p99 * 1000.0).round() / 1000.0);
        }
        print_json_with(&value, verbose);
    }
    Ok(0)
}

fn collect_sim_metrics(
    app: &mut mp_runtime::GameApp,
    script: Option<mp_runtime::InputScript>,
    ticks: u64,
    mut step_samples_ms: Option<&mut Vec<f64>>,
) -> Vec<mp_tools::sim_metrics::FrameMetric> {
    let mut prev_ids: std::collections::BTreeSet<u64> =
        app.snapshot().entities.into_iter().map(|e| e.id).collect();
    let mut rows = Vec::with_capacity(ticks.min(1024) as usize);
    let mut replay = mp_runtime::replay::Replay::new(app, script);
    for _ in 0..ticks {
        let t0 = step_samples_ms.as_ref().map(|_| Instant::now());
        replay.step(app);
        if let (Some(t0), Some(samples)) = (t0, step_samples_ms.as_deref_mut()) {
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let snap = app.snapshot();
        let cur_ids: std::collections::BTreeSet<u64> = snap.entities.iter().map(|e| e.id).collect();
        let spawned = cur_ids.difference(&prev_ids).count();
        let despawned = prev_ids.difference(&cur_ids).count();
        let score = app
            .storage()
            .get("score")
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.trim().parse::<i64>().ok());
        rows.push(mp_tools::sim_metrics::FrameMetric {
            tick: snap.tick,
            time_seconds: snap.time_seconds,
            entity_count: snap.entities.len(),
            spawned,
            despawned,
            score,
            dropped_colliders: app.dropped_colliders(),
            state_hash: snap.state_hash,
        });
        prev_ids = cur_ids;
    }
    rows
}

#[allow(clippy::too_many_arguments)] // one parameter per flag keeps the CLI 1:1
fn cmd_snap(
    scene_path: &Path,
    tick: u64,
    input: Option<&Path>,
    seed: Option<u64>,
    date: Option<&str>,
    out: &Path,
    width: Option<u32>,
    height: Option<u32>,
    expect_state: Option<&Path>,
    expect_text: &[String],
    debug_overlay: Option<&str>,
    verbose: bool,
    json_output: bool,
    no_build: bool,
    profile: Option<&str>,
    no_audio: bool,
    run_init: bool,
) -> Result<u8, CliError> {
    let text_assertions: Vec<snap_expect_text::TextAssertion> = expect_text
        .iter()
        .map(|raw| snap_expect_text::TextAssertion::parse(raw))
        .collect::<Result<_, _>>()?;
    let overlay_layers = debug_overlay
        .map(snap_overlay::OverlayLayers::parse)
        .transpose()?;
    let settings = manifest::Manifest::for_input(scene_path)?;
    if tick > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--tick {tick} exceeds maximum of {} ticks",
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    let script = input.map(diagnostic::read_input_script).transpose()?;
    let seed = mp_tools::launch_defaults::effective_seed(
        seed.or_else(|| script.as_ref().and_then(|s| s.seed)),
        settings.sim.as_ref(),
    );
    let date = sim_date(
        date,
        script.as_ref().and_then(|s| s.date.as_deref()),
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    // `--scene` also accepts a project directory: resolve its scene first, so a
    // dispatched game binary is handed a file and never reports "Is a directory".
    let resolved;
    let scene_path = if scene_path.is_dir() {
        resolved = project::resolve_scene(scene_path)?;
        resolved.as_path()
    } else {
        scene_path
    };
    if let Some((root, package)) = project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".to_owned(),
            absolute_path(scene_path)?.display().to_string(),
            "--tick".to_owned(),
            tick.to_string(),
            "--seed".to_owned(),
            seed.to_string(),
            "--date".to_owned(),
            format!("{:04}-{:02}-{:02}", date.0, date.1, date.2),
            "--out".to_owned(),
            absolute_path(out)?.display().to_string(),
        ];
        if let Some(input) = input {
            args.extend([
                "--input".to_owned(),
                absolute_path(input)?.display().to_string(),
            ]);
        }
        if let Some(width) = width {
            args.extend(["--width".to_owned(), width.to_string()]);
        }
        if let Some(height) = height {
            args.extend(["--height".to_owned(), height.to_string()]);
        }
        if let Some(expected) = expect_state {
            args.extend([
                "--expect-state".to_owned(),
                absolute_path(expected)?.display().to_string(),
            ]);
        }
        for raw in expect_text {
            args.extend(["--expect-text".to_owned(), raw.clone()]);
        }
        if json_output {
            args.push("--json".to_owned());
        }
        if verbose {
            args.push("--verbose".to_owned());
        }
        if no_build {
            return run_compiled_no_build_with_profile(&root, &package, "snap", args, profile);
        }
        return run_compiled_with_options(&root, &package, "snap", args, profile, no_audio);
    }
    let scene = project::load_scene(scene_path)?;
    let (canvas_width, canvas_height) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = width.unwrap_or(canvas_width);
    let height = height.unwrap_or(canvas_height);
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(CliError::validation(format!(
            "snapshot size {width}x{height} is outside 1..=16384"
        )));
    }

    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(scene_path),
    ));
    let script_plugin = if (run_init || tick > 0) && settings.features.scripting {
        let root = mp_platform::assets::project_root(scene_path);
        let scripts_dir = root.join("scripts");
        let entry = scripts_dir.join("main.luau");
        std::fs::read_to_string(&entry).ok().map(|src| {
            let mut cfg = mp_script::ScriptConfig::default();
            if scripts_dir.is_dir() {
                cfg.root_dir = Some(scripts_dir);
            }
            mp_script::ScriptPlugin::from_source("scripts/main.luau", &src, cfg)
        })
    } else {
        None
    };
    let mut app = if let Some(plugin) = script_plugin.as_ref() {
        mp_runtime::GameApp::from_scene_with_source_and_plugin(
            scene,
            seed,
            source.clone(),
            scene_path.to_path_buf(),
            plugin,
        )
    } else {
        mp_runtime::GameApp::from_scene_with_source(
            scene,
            seed,
            source.clone(),
            scene_path.to_path_buf(),
        )
    }
    .map_err(|error| CliError::validation(error.to_string()))?;
    app.set_utc_date_override(Some(date));
    let ui = if tick == 0 && script.is_none() {
        app.prepare_initial_frame();
        let mut ui = None;
        app.present_headless_ui(&mut ui);
        ui
    } else {
        mp_runtime::replay::run_replay_with_ui(&mut app, script, tick)
    };

    let mut renderer = HeadlessRenderer::new(width, height)
        .map_err(|error| CliError::toolchain(error.to_string()))?;
    let _textures = upload_headless_assets(&app, &mut renderer)?;

    let clear = app.clear_color();
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas_width as f32 / canvas_height as f32,
    ));
    renderer.render(
        clear,
        &app.quads(),
        (canvas_width, canvas_height),
        app.camera_view(),
        viewport,
    );
    // Styled UI passes on top of the entity frame (text-first diagnostics
    // land in --json below; the PNG shows the same layered result).
    let mut ui_diag = None;
    if let Some(tree) = ui.as_ref() {
        let (theme, font) = mp_runtime::ui::ui_style_for(&app);
        let mut diagnostics = mp_runtime::ui::ui_diagnostics_for(
            tree,
            &theme,
            font,
            [canvas_width as f32, canvas_height as f32],
        );
        diagnostics.include_runtime(&app);
        ui_diag = Some(diagnostics);
        mp_runtime::ui::render_headless_ui(
            &mut renderer,
            tree,
            &theme,
            font,
            (canvas_width, canvas_height),
            app.camera_view(),
            viewport,
            app.safe_area(),
        );
    }
    if ui_diag.is_none() && (app.missing_text_fonts() > 0 || app.dropped_labels() > 0) {
        let mut diagnostics = mp_runtime::ui::UiDiagnostics::default();
        diagnostics.include_runtime(&app);
        ui_diag = Some(diagnostics);
    }
    let mut rgba = renderer
        .read_rgba()
        .map_err(|error| CliError::toolchain(error.to_string()))?;
    let overlay_counts = overlay_layers.map(|layers| {
        snap_overlay::composite(
            &mut rgba,
            width,
            height,
            (canvas_width, canvas_height),
            viewport,
            &app,
            ui.as_ref(),
            layers,
        )
    });

    // Compare against the authored clear colour with a +-1 sRGB tolerance for
    // linear-to-sRGB hardware quantization so uniform non-clear frames pass.
    let background = app.background_srgb8();
    let stats = mp_tools::pixel_stats_within(&rgba, background, 1);
    // One snapshot per invocation: `snapshot()` canonicalises the whole world.
    let snapshot = app.snapshot();
    // Write the frame before any blank verdict: a blank snapshot is still
    // evidence the caller can open and inspect.
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|error| CliError::asset(format!("could not write {}: {error}", out.display())))?;
    if stats.non_background == 0 {
        // A blank frame means the scene rendered nothing: a scene/asset
        // problem (exit 1), never a toolchain failure.
        let hint = if tick == 0 {
            " (hint: tick 0 renders before the first fixed update; retry with --tick 1 or --run-init)"
        } else {
            ""
        };
        let message = format!(
            "rendered frame is blank ({width}x{height}, {} non-background px, {} colours){hint}",
            stats.non_background, stats.distinct_colours
        );
        if json_output {
            let mut value = json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "scene": scene_path.display().to_string(),
                "out": out.display().to_string(),
                "width": width,
                "height": height,
                "non_background_pixels": stats.non_background,
                "distinct_colours": stats.distinct_colours,
                "error": message,
            });
            if let Some(diag) = &ui_diag
                && (diag.missing_text_fonts > 0 || diag.dropped_labels > 0)
            {
                value["ui"] = if verbose {
                    serde_json::to_value(diag).expect("ui diagnostics serialise")
                } else {
                    serde_json::to_value(diag.summary()).expect("ui summary serialises")
                };
            }
            if verbose {
                print_json_verbose(&value);
            } else {
                print_json(&value);
            }
            return Ok(EXIT_VALIDATION);
        }
        return Err(CliError::validation(message));
    }

    let info = renderer.adapter_info();
    if let Some(expected_path) = expect_state {
        let canonical = app.canonical_state_string();
        let expected = std::fs::read_to_string(expected_path).map_err(|error| {
            CliError::asset(format!(
                "could not read expected state {}: {error}",
                expected_path.display()
            ))
        })?;
        let diff = mp_runtime::state_diff::diff_state_json(
            &expected,
            &canonical,
            mp_runtime::state_diff::DEFAULT_DIFF_LIMIT,
        )
        .map_err(|error| {
            CliError::asset(format!(
                "invalid expected state {}: {error}",
                expected_path.display()
            ))
        })?;
        if !diff.is_empty() {
            let first = diff.first.first();
            let path_text = first.map(|entry| entry.path.clone()).unwrap_or_default();
            let message = format!(
                "state differs from {} at {} ({} differences)",
                expected_path.display(),
                if path_text.is_empty() {
                    "<root>"
                } else {
                    &path_text
                },
                diff.total
            );
            if json_output {
                let mut value = json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                    "scene": scene_path.display().to_string(),
                    "out": out.display().to_string(),
                    "tick": snapshot.tick,
                    "state_hash": snapshot.state_hash,
                    "total_diffs": diff.total,
                    "first_diff_path": path_text,
                    "truncated": diff.truncated,
                    "error": message,
                });
                if let Some(entry) = first {
                    value["expected"] = entry.expected.clone();
                    value["actual"] = entry.actual.clone();
                }
                if verbose {
                    print_json_verbose(&value);
                } else {
                    print_json(&value);
                }
                return Ok(EXIT_DIVERGENCE);
            }
            return Err(CliError::divergence(message));
        }
    }
    let text_assertions_passed = if !text_assertions.is_empty() {
        match snap_expect_text::evaluate_all(&app, ui.as_ref(), &text_assertions) {
            Ok(n) => Some(n),
            Err(mismatch) => {
                let err_json = snap_expect_text::mismatch_json(
                    &scene_path.display().to_string(),
                    &out.display().to_string(),
                    app.tick(),
                    &mismatch,
                );
                if json_output {
                    if verbose {
                        print_json_verbose(&err_json);
                    } else {
                        print_json(&err_json);
                    }
                    return Ok(EXIT_DIVERGENCE);
                }
                return Err(CliError::divergence(
                    err_json["error"]
                        .as_str()
                        .unwrap_or("text assertion failed"),
                ));
            }
        }
    } else {
        None
    };
    if json_output {
        let mut value = json!({
            "ok": true,
            "scene": scene_path.display().to_string(),
            "out": out.display().to_string(),
            "width": width,
            "height": height,
            "tick": app.tick(),
            "entities": snapshot.entities.len(),
            "non_background_pixels": stats.non_background,
            "distinct_colours": stats.distinct_colours,
            "state_hash": snapshot.state_hash,
            "draw_calls": renderer.last_draw_calls(),
            "batch_count": renderer.last_batch_count(),
            "adapter": info.name,
            "backend": info.backend,
        });
        if let Some(diag) = &ui_diag {
            // Agents read the summary by default; `--verbose` keeps full detail.
            value["ui"] = if verbose {
                serde_json::to_value(diag).expect("ui diagnostics serialise")
            } else {
                serde_json::to_value(diag.summary()).expect("ui summary serialises")
            };
        }
        if let (Some(layers), Some(counts)) = (overlay_layers, overlay_counts) {
            value["overlay_layers"] = json!(layers.names());
            value["overlay_counts"] = json!({
                "bounds": counts.bounds,
                "colliders": counts.colliders,
                "ui": counts.ui,
                "safe_area": counts.safe_area,
                "pixels_drawn": counts.pixels_drawn,
            });
        }
        if let Some(passed) = text_assertions_passed {
            value["text_assertions_passed"] = json!(passed);
        }
        if verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
    } else {
        println!(
            "wrote {} ({width}x{height}, {} shaped pixels, {} colours)",
            out.display(),
            stats.non_background,
            stats.distinct_colours
        );
    }
    Ok(0)
}

pub(crate) fn load_snap_app(
    scene_path: &Path,
    tick: u64,
    seed: Option<u64>,
    date: Option<&str>,
) -> Result<mp_runtime::GameApp, CliError> {
    let settings = manifest::Manifest::for_input(scene_path)?;
    if tick > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--tick {tick} exceeds maximum of {} ticks",
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    let seed = mp_tools::launch_defaults::effective_seed(seed, settings.sim.as_ref());
    let date = sim_date(
        date,
        None,
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    let resolved;
    let scene_path = if scene_path.is_dir() {
        resolved = project::resolve_scene(scene_path)?;
        resolved.as_path()
    } else {
        scene_path
    };
    let scene = project::load_scene(scene_path)?;
    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(scene_path),
    ));
    let mut app =
        mp_runtime::GameApp::from_scene_with_source(scene, seed, source, scene_path.to_path_buf())
            .map_err(|error| CliError::validation(error.to_string()))?;
    app.set_utc_date_override(Some(date));
    if tick == 0 {
        app.prepare_initial_frame();
    } else {
        app.run_ticks(tick);
    }
    Ok(app)
}

fn upload_headless_assets(
    app: &mp_runtime::GameApp,
    renderer: &mut HeadlessRenderer,
) -> Result<Vec<Texture2D>, CliError> {
    let (backend, r2d) = renderer.split_backend_and_renderer();
    let mut textures = BTreeMap::new();
    for upload in app.texture_uploads() {
        textures.insert(upload.slot, upload.load(backend).map_err(CliError::asset)?);
    }
    for (&slot, texture) in &textures {
        r2d.register_texture_at(backend, slot, texture.id)
            .map_err(CliError::asset)?;
    }
    r2d.retain_texture_slots(backend, |slot| textures.contains_key(&slot));
    Ok(textures.into_values().collect())
}

fn cmd_preview(
    path: &Path,
    phone_frame: bool,
    overlays: &[String],
    shader: Option<&Path>,
) -> Result<u8, CliError> {
    cmd_preview_with(path, phone_frame, overlays, shader, None, None, None)
}

fn cmd_record(
    path: &Path,
    out: &Path,
    seed: Option<u64>,
    date: Option<&str>,
    phone_frame: bool,
) -> Result<u8, CliError> {
    let settings = manifest::Manifest::for_input(path)?;
    let seed = mp_tools::launch_defaults::effective_seed(seed, settings.sim.as_ref());
    let date = sim_date(
        date,
        None,
        settings
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref()),
    )?;
    cmd_preview_with(
        path,
        phone_frame,
        &[],
        None,
        Some(seed),
        Some(date),
        Some(out),
    )
}

#[cfg(feature = "preview")]
fn cmd_preview_with(
    path: &Path,
    phone_frame: bool,
    overlays: &[String],
    shader: Option<&Path>,
    seed: Option<u64>,
    date: Option<mp_runtime::calendar::UtcDate>,
    record_out: Option<&Path>,
) -> Result<u8, CliError> {
    let settings = manifest::Manifest::for_input(path)?;
    let seed = mp_tools::launch_defaults::effective_seed(seed, settings.sim.as_ref());
    let initial_window_size = mp_tools::launch_defaults::initial_window(settings.window.as_ref())
        .map_err(CliError::validation)?;
    if let Some((root, package)) = project::compiled_runner(path) {
        let mut args = vec![
            "--window-width".to_owned(),
            initial_window_size.0.to_string(),
            "--window-height".to_owned(),
            initial_window_size.1.to_string(),
        ];
        args.extend(["--seed".to_owned(), seed.to_string()]);
        if let Some(date) = date {
            args.extend([
                "--date".to_owned(),
                mp_runtime::calendar::format_utc_date(date),
            ]);
        }
        if let Some(record_out) = record_out {
            if date.is_none() {
                return Err(CliError::validation(
                    "recording requires a pinned simulation date",
                ));
            }
            args.extend([
                "--record-out".to_owned(),
                absolute_path(record_out)?.display().to_string(),
            ]);
        }
        if path.is_file() {
            args.extend([
                "--scene".to_owned(),
                absolute_path(path)?.display().to_string(),
            ]);
        } else {
            args.extend([
                "--path".to_owned(),
                absolute_path(path)?.display().to_string(),
            ]);
        }
        if phone_frame {
            args.push("--phone-frame".to_owned());
        }
        if !overlays.is_empty() {
            args.extend(["--overlays".to_owned(), overlays.join(",")]);
        }
        if let Some(shader) = shader {
            args.extend([
                "--shader".to_owned(),
                absolute_path(shader)?.display().to_string(),
            ]);
        }
        return run_compiled(&root, &package, "preview", args);
    }
    let scene_path = project::resolve_scene(path)?;
    let scene = project::load_scene(&scene_path)?;
    let title = format!("MindPalace — {}", scene.name);
    let asset_root = mp_platform::assets::project_root(&scene_path);
    mp_desktop::run(mp_desktop::PreviewOptions {
        title,
        initial_window_size,
        scene,
        seed,
        date,
        record_out: record_out.map(Path::to_path_buf),
        scene_path,
        phone_frame,
        shader_path: shader.map(Path::to_path_buf),
        plugin: None,
        asset_source: Some(Arc::new(FsAssetSource::new(asset_root))),
        audio_bank: None,
        asset_dirs: Vec::new(),
        shader_dirs: Vec::new(),
        script_dirs: Vec::new(),
        on_script_reload: None,
        overlays: mp_desktop::OverlayFlags::from_names(overlays.iter().map(String::as_str)),
        screenshot_writer: Some(|path, w, h, rgba| mp_tools::write_png(path, w, h, rgba)),
    })
    .map_err(|error| match error {
        mp_desktop::DesktopError::Scene(_) => CliError::validation(error.to_string()),
        mp_desktop::DesktopError::Shader { .. } => CliError::asset(error.to_string()),
        mp_desktop::DesktopError::Record(_) => CliError::asset(error.to_string()),
        _ => CliError::toolchain(error.to_string()),
    })?;
    Ok(0)
}

#[cfg(not(feature = "preview"))]
fn cmd_preview_with(
    _path: &Path,
    _phone_frame: bool,
    _overlays: &[String],
    _shader: Option<&Path>,
    _seed: Option<u64>,
    _date: Option<mp_runtime::calendar::UtcDate>,
    _record_out: Option<&Path>,
) -> Result<u8, CliError> {
    Err(CliError::toolchain(
        "desktop window preview disabled; rebuild with --features preview or use mp preview --port 8080",
    ))
}

pub(crate) fn failure_fields(report: &mut Value, code: u8, message: &str) {
    report["exit_code"] = json!(code);
    report["error"] = json!(message);
}

#[test]
fn bench_gate_failure_has_complete_json_envelope() {
    let mut report = json!({"ok":false,"frames":20});
    bench_status(&mut report, false);
    assert_eq!(report["exit_code"], 4);
    assert_eq!(report["error"], "benchmark timing gate failed");
    assert_eq!(report["frames"], 20);
}

#[test]
fn snap_modes_reject_direct_conflicts() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            use clap::CommandFactory;
            let command = Cli::command();
            for args in [
                vec!["mp", "snap", "--shots", "shots.json", "--matrix"],
                vec!["mp", "snap", "--ascii", "--dom"],
                vec!["mp", "snap", "--matrix", "--width", "320"],
            ] {
                assert!(command.clone().try_get_matches_from(args).is_err());
            }
        })
        .expect("spawn snap modes thread")
        .join()
        .expect("snap modes thread panicked");
}
fn bench_verdict(profile: &str, measured_ok: bool) -> (bool, bool, Option<&'static str>, u8) {
    let gate_applies = profile == "release";
    let pass = measured_ok || !gate_applies;
    let note =
        (!gate_applies).then_some("timing gates target --release builds; this is a debug run");
    let exit_code = if pass { 0 } else { EXIT_TOOLCHAIN };
    (gate_applies, pass, note, exit_code)
}

fn bench_status(report: &mut Value, pass: bool) {
    if !pass {
        failure_fields(report, EXIT_TOOLCHAIN, "benchmark timing gate failed");
    }
}

fn cmd_bench(quads: usize, frames: u64, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    if quads == 0 || frames == 0 {
        return Err(CliError::validation(
            "--quads and --frames must be positive",
        ));
    }
    let mut renderer = HeadlessRenderer::new(1080, 2400)
        .map_err(|error| CliError::toolchain(error.to_string()))?;
    let mut batch = mp_render_2d::QuadBatch::with_capacity(quads);
    let mut build_ms = Vec::with_capacity(frames as usize);
    let mut frame_ms = Vec::with_capacity(frames as usize);

    for frame in 0..frames {
        let frame_started = Instant::now();
        let build_started = Instant::now();
        batch.clear();
        for index in 0..quads {
            let x = (index % 40) as f32 * 27.0 + 13.5;
            let y = (index / 40) as f32 * 27.0 + 13.5;
            batch.push(mp_render_2d::QuadInstance::sprite(
                [x, y],
                [24.0, 24.0],
                (frame as f32 + index as f32) * 0.001,
                [0.0, 0.0, 1.0, 1.0],
                [0.3, 0.7, 1.0, 1.0],
                0,
                (index % 17) as f32,
            ));
        }
        batch.build();
        build_ms.push(build_started.elapsed().as_secs_f64() * 1000.0);
        renderer.render(
            Color::new(0.02, 0.02, 0.04, 1.0),
            batch.instances(),
            (1080, 2400),
            mp_render_2d::CameraView::default(),
            None,
        );
        frame_ms.push(frame_started.elapsed().as_secs_f64() * 1000.0);
    }

    let avg_build_ms = build_ms.iter().sum::<f64>() / frames as f64;
    let mut sorted_frames = frame_ms.clone();
    sorted_frames.sort_by(f64::total_cmp);
    let p95_index = ((frames as f64 * 0.95).ceil() as usize).saturating_sub(1);
    let p95_frame_ms = sorted_frames[p95_index.min(sorted_frames.len() - 1)];
    let max_build_ms = build_ms.iter().copied().fold(0.0, f64::max);
    // Timing gates describe a release build. A debug run is informational:
    // reporting it as an exit-4 toolchain failure would be a false alarm.
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let measured = avg_build_ms < 1.0 && max_build_ms < 1.0 && p95_frame_ms < 16.6;
    let (gate_applies, pass, note, _exit_code) = bench_verdict(profile, measured);
    if json_output {
        let mut report = json!({
            "ok": pass,
            "profile": profile,
            "timing_gate_applies": gate_applies,
            "measured_ok": measured,
            "quads": quads,
            "frames": frames,
            "avg_batch_build_ms": avg_build_ms,
            "max_batch_build_ms": max_build_ms,
            "p95_frame_ms": p95_frame_ms,
            "gates": { "batch_build_ms": 1.0, "p95_frame_ms": 16.6 },
        });
        bench_status(&mut report, pass);
        if let Some(note) = note {
            report["note"] = json!(note);
        }
        print_json_with(&report, verbose);
    } else {
        println!("quads             {quads}");
        println!("frames            {frames}");
        println!("profile           {profile}");
        println!("avg batch build   {avg_build_ms:.3} ms");
        println!("max batch build   {max_build_ms:.3} ms");
        println!("p95 frame         {p95_frame_ms:.3} ms");
        if let Some(note) = note {
            println!("note              {note}");
        }
        println!("status            {}", if pass { "ok" } else { "FAILED" });
    }
    Ok(if pass { 0 } else { EXIT_TOOLCHAIN })
}

struct DoctorOptions<'a> {
    path: Option<&'a Path>,
    json_output: bool,
    verbose: bool,
    web: bool,
    timing: bool,
    record_engine_path: Option<&'a Path>,
    api_diff: bool,
    repair_shell: bool,
    dry_run: bool,
    force: bool,
    engine_flag: Option<&'a Path>,
}

fn cmd_doctor(options: DoctorOptions<'_>) -> Result<u8, CliError> {
    let DoctorOptions {
        path,
        json_output,
        verbose,
        web,
        timing,
        record_engine_path,
        api_diff,
        repair_shell,
        dry_run,
        force,
        engine_flag,
    } = options;
    if timing {
        if web || record_engine_path.is_some() || api_diff || repair_shell || dry_run || force {
            return Err(CliError::validation(
                "--timing cannot be combined with --web, --record-engine-path, --api-diff, --repair-shell, --dry-run, or --force",
            ));
        }
        if path.is_some() {
            return Err(CliError::validation("doctor --timing does not accept PATH"));
        }
        return doctor_timing::run(engine_flag, json_output, verbose);
    }
    if web {
        if record_engine_path.is_some() || api_diff || repair_shell || dry_run || force {
            return web_build::doctor_usage(
                "--web cannot be combined with --record-engine-path, --api-diff, --repair-shell, --dry-run, or --force",
                json_output,
                verbose,
            );
        }
        return web_build::cmd_doctor_web(path, json_output, verbose);
    }
    if api_diff && repair_shell {
        return Err(CliError::validation(
            "--api-diff cannot be combined with --repair-shell",
        ));
    }
    if (dry_run || force) && !repair_shell {
        return Err(CliError::validation(
            "--dry-run and --force require --repair-shell",
        ));
    }
    if (api_diff || repair_shell) && record_engine_path.is_some() {
        return Err(CliError::validation(
            "--record-engine-path cannot be combined with --api-diff or --repair-shell",
        ));
    }
    if !api_diff && !repair_shell && path.is_some() {
        return Err(CliError::validation(
            "doctor PATH requires --api-diff or --repair-shell",
        ));
    }
    if api_diff {
        return api_diff::run(
            path.unwrap_or(Path::new(".")),
            json_output,
            verbose,
            engine_flag,
        );
    }
    if repair_shell {
        return crate::templates::repair_android_shell(
            path.unwrap_or(Path::new(".")),
            json_output,
            verbose,
            dry_run,
            force,
        );
    }
    if let Some(dir) = record_engine_path {
        match crate::engine_path::record_engine_root(dir) {
            Ok(file) => {
                if json_output {
                    print_json_with(
                        &json!({
                            "ok": true,
                            "recorded_engine_root": dir.display().to_string(),
                            "record_file": file.display().to_string(),
                        }),
                        verbose,
                    );
                } else {
                    println!(
                        "recorded engine root {} ({})",
                        dir.display(),
                        file.display()
                    );
                }
                return Ok(0);
            }
            Err(message) => {
                if json_output {
                    print_json_with(
                        &json!({ "ok": false,"exit_code":EXIT_TOOLCHAIN, "error": message }),
                        verbose,
                    );
                } else {
                    eprintln!("mp: {message}");
                }
                return Ok(EXIT_TOOLCHAIN);
            }
        }
    }
    let rustc = command_version("rustc");
    let cargo = command_version("cargo");
    let android_home = std::env::var("ANDROID_HOME")
        .ok()
        .or_else(|| std::env::var("ANDROID_SDK_ROOT").ok());
    let android_ndk = android_toolchain::ndk().map(|path| path.to_string_lossy().into_owned());

    let gpu = doctor_gpu::probe();

    let ok = gpu.get("error").is_none() && rustc.is_some() && cargo.is_some();
    let engine = crate::engine_path::resolve_engine_root(engine_flag);
    let (engine_root, engine_source, engine_ok, engine_error) = match &engine {
        Ok(root) => (
            Some(root.path.display().to_string()),
            Some(root.source.as_str()),
            true,
            None,
        ),
        Err(message) => {
            if crate::engine_path::is_standalone_unset(engine_flag) {
                (None, Some("standalone"), true, None)
            } else {
                (None, None, false, Some(message.clone()))
            }
        }
    };

    let mut warnings = Vec::new();
    let cargo_home_env = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    let home_env = std::env::var_os("HOME").map(PathBuf::from);
    if rustc.is_none() {
        if let Some(hint) =
            probe_cargo_bin_hint(cargo_home_env.as_deref(), home_env.as_deref(), "rustc")
        {
            warnings.push(hint);
        } else {
            warnings.push("rustc is not installed".to_owned());
        }
    }
    if cargo.is_none() {
        if let Some(hint) =
            probe_cargo_bin_hint(cargo_home_env.as_deref(), home_env.as_deref(), "cargo")
        {
            warnings.push(hint);
        } else {
            warnings.push("cargo is not installed".to_owned());
        }
    }
    if !engine_ok {
        warnings.push(
            engine_error
                .clone()
                .unwrap_or_else(|| "engine checkout is unavailable".to_owned()),
        );
    }
    let extras = toolchain_preflight::probe_doctor_extras();
    warnings.extend(extras.warnings());
    warnings.extend(version_skew::check_project_version_skew(Path::new(".")));
    let mut report = json!({
        "ok": ok,
        "mp_version": env!("CARGO_PKG_VERSION"),
        "skill_pack_version": crate::agent_pack::SKILL_PACK_VERSION,
        "api_digest": crate::agent_pack::api_digest(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "rustc": rustc,
        "cargo": cargo,
        "android_home": android_home,
        "android_ndk_home": android_ndk,
        "engine_root": engine_root,
        "engine_source": engine_source,
        "engine_ok": engine_ok,
        "engine_error": engine_error,
        "warnings": warnings,
        "luau_analyze": if crate::script_check::luau_analyze_available() { "installed" } else { "not_installed" },
        "gpu": gpu,
    });
    extras.insert_json(&mut report);

    if !ok {
        report["exit_code"] = json!(EXIT_TOOLCHAIN);
        report["error"] = json!("doctor checks failed");
    }
    if json_output {
        print_json_with(&report, verbose);
    } else {
        println!("mp          {}", env!("CARGO_PKG_VERSION"));
        println!(
            "skill pack  v{} ({})",
            crate::agent_pack::SKILL_PACK_VERSION,
            crate::agent_pack::api_digest()
        );
        println!(
            "platform    {} / {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        println!("rustc       {}", rustc.as_deref().unwrap_or("NOT FOUND"));
        println!("cargo       {}", cargo.as_deref().unwrap_or("NOT FOUND"));
        println!(
            "rustfmt     {}",
            extras
                .rustfmt
                .as_deref()
                .unwrap_or("NOT FOUND (rustup component add rustfmt)")
        );
        println!(
            "clippy      {}",
            extras
                .clippy
                .as_deref()
                .unwrap_or("NOT FOUND (rustup component add clippy)")
        );
        println!(
            "cargo-ndk   {}",
            extras.cargo_ndk.as_deref().unwrap_or("not installed")
        );
        println!(
            "jdk         {}",
            extras
                .jdk
                .as_deref()
                .unwrap_or("not configured (JDK 17/21 required for Android)")
        );
        println!(
            "sccache     {}",
            extras.sccache.as_deref().unwrap_or("not installed")
        );
        println!(
            "cache dir   {}",
            extras.shared_target_dir.as_deref().unwrap_or("unavailable")
        );
        if let Some(linux_summary) = extras.linux.summary_line() {
            println!("linux deps  {linux_summary}");
        }
        println!("engine_ok   {engine_ok}");
        for warning in report["warnings"].as_array().into_iter().flatten() {
            if let Some(warning) = warning.as_str() {
                println!("warning     {warning}");
            }
        }
        println!(
            "android sdk {}",
            android_home.as_deref().unwrap_or("not configured")
        );
        println!(
            "android ndk {}",
            android_ndk.as_deref().unwrap_or("not configured")
        );
        match &engine {
            Ok(root) => println!(
                "engine      {} ({})",
                root.path.display(),
                root.source.as_str()
            ),
            Err(message) => println!("engine      ERROR: {message}"),
        }
        match report["gpu"].get("error").and_then(Value::as_str) {
            Some(error) => println!("gpu         ERROR: {error}"),
            None => println!(
                "gpu         {} ({})",
                report["gpu"]["name"].as_str().unwrap_or("?"),
                report["gpu"]["backend"].as_str().unwrap_or("?")
            ),
        }
        println!("status      {}", if ok { "ok" } else { "FAILED" });
    }

    if ok { Ok(0) } else { Ok(EXIT_TOOLCHAIN) }
}

fn cmd_bake(command: BakeCommand) -> Result<u8, CliError> {
    match command {
        BakeCommand::Spine {
            input,
            out,
            inspect,
            max_bones,
            max_slots,
            max_bytes,
            fps,
            scale,
            json,
            verbose,
        } => bake_spine_command::run(bake_spine_command::BakeSpineCliOptions {
            input,
            out,
            inspect,
            max_bones,
            max_slots,
            max_bytes,
            fps,
            scale,
            json,
            verbose,
        }),
        BakeCommand::Mesh {
            input,
            out,
            inspect,
            max_triangles,
            max_vertices,
            stats,
            lods,
            ktx2,
            legacy_mpm1,
            json,
            verbose,
        } => bake_mesh_command::run(bake_mesh_command::BakeMeshOptions {
            input,
            out,
            inspect,
            max_triangles,
            max_vertices,
            stats,
            lods,
            ktx2,
            legacy_mpm1,
            json,
            verbose,
        }),
        BakeCommand::Font {
            input,
            out,
            inspect,
            max_glyphs,
            max_bytes,
            size,
            px_range,
            charset,
            preset,
            chars_file,
            strict,
            json,
            verbose,
        } => bake_font_command::run(bake_font_command::BakeFontOptions {
            input,
            out,
            inspect,
            max_glyphs,
            max_bytes,
            size,
            px_range,
            charset,
            preset,
            chars_file,
            strict,
            json,
            verbose,
        }),
        BakeCommand::Atlas {
            input,
            out,
            inspect,
            max_sprites,
            max_bytes,
            frames,
            padding,
            extrude,
            max_size,
            pot,
            no_trim,
            scale,
            preview_png,
            filter,
            json,
            verbose,
        } => bake_atlas_command::run(bake_atlas_command::BakeAtlasOptions {
            input,
            out,
            inspect,
            max_sprites,
            max_bytes,
            frames,
            padding,
            extrude,
            max_size,
            pot,
            no_trim,
            scale,
            preview_png,
            filter: if filter == "nearest" {
                mp_schema::assets::AtlasFilter::Nearest
            } else {
                mp_schema::assets::AtlasFilter::Linear
            },
            json,
            verbose,
        }),
    }
}

/// Check `$CARGO_HOME/bin` and `$HOME/.cargo/bin` when a Rust tool is missing from `PATH`.
fn probe_cargo_bin_hint(
    cargo_home: Option<&Path>,
    home: Option<&Path>,
    tool: &str,
) -> Option<String> {
    let exe = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
    if let Some(dir) = cargo_home
        && dir.join("bin").join(&exe).is_file()
    {
        return Some(format!(
            "{tool} not on PATH, but found in {}/bin; run: export PATH=\"{}/bin:$PATH\"",
            dir.display(),
            dir.display()
        ));
    }
    if let Some(dir) = home
        && dir.join(".cargo").join("bin").join(&exe).is_file()
    {
        return Some(format!(
            "{tool} not on PATH, but found in {}/.cargo/bin; run: export PATH=\"$HOME/.cargo/bin:$PATH\"",
            dir.display()
        ));
    }
    None
}

#[test]
fn probe_cargo_bin_hint_detects_home_cargo_bin() {
    let root = std::env::temp_dir().join(format!("mp-doctor-hint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join(".cargo/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let rustc = bin.join(format!("rustc{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&rustc, b"").unwrap();
    let hint = probe_cargo_bin_hint(None, Some(&root), "rustc").expect("hint expected");
    assert!(hint.contains(r#"export PATH="$HOME/.cargo/bin:$PATH""#));
    assert!(probe_cargo_bin_hint(None, Some(&root), "cargo").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

fn command_version(program: &str) -> Option<String> {
    let output = ProcessCommand::new(program)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

/// Render a validation report as the `report` member of the JSON error envelope.
///
/// Uses the same `errors`/`warnings` keys as the per-command payloads, so an
/// agent parses one shape no matter which command failed.
fn report_to_json(report: &ValidationReport) -> Value {
    json!({
        "ok": false,
        "errors": report.errors,
        "warnings": report.warnings,
    })
}

fn print_validation_text(report: &ValidationReport) {
    for error in &report.errors {
        eprintln!(
            "{}: {} [{}] {}",
            error.file, error.path, error.code, error.message
        );
    }
    for warning in &report.warnings {
        eprintln!(
            "{}: {} [{}] warning: {}",
            warning.file, warning.path, warning.code, warning.message
        );
    }
}

fn print_json(value: &Value) {
    print_json_with(value, false);
}

/// Print `value`, capped at 32 KB unless the command opted into `--verbose`.
pub(crate) fn print_json_with(value: &Value, verbose: bool) {
    // Every `--json` payload is capped unless the command opted into
    // `--verbose`, so a runaway array can never blow an agent's context.
    let mut report = value.clone();
    if manifest::defaults_used() && report.is_object() {
        report["manifest_defaults"] = json!(true);
    }
    let budget = mp_runtime::json_budget::enforce(report, verbose);
    println!(
        "{}",
        serde_json::to_string_pretty(&budget.value).expect("JSON values are serialisable")
    );
}

/// Include command metadata but bypass the 32 KB stdout cap.
fn print_json_verbose(value: &Value) {
    print_json_with(value, true);
}

fn cmd_schema_digest(three_d: bool, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    let schema = if three_d {
        mp_tools::scene3d_schema_value()
    } else {
        mp_tools::scene_schema_value()
    };
    let digest = schema_digest::digest(&schema);
    let text =
        schema_digest::check_digest_ceiling(&digest, three_d).map_err(CliError::validation)?;
    if json_output {
        print_json_with(&schema_digest::render_json(&digest), verbose);
    } else {
        print!("{text}");
    }
    Ok(0)
}

#[cfg(test)]
mod bench_verdict_tests {
    use super::*;

    #[test]
    fn bench_verdict_enforces_release_timing_gate_and_debug_note() {
        let (gate, pass, note, code) = bench_verdict("release", true);
        assert!(gate);
        assert!(pass);
        assert!(note.is_none());
        assert_eq!(code, 0);

        let (gate, pass, note, code) = bench_verdict("release", false);
        assert!(gate);
        assert!(!pass);
        assert!(note.is_none());
        assert_eq!(code, EXIT_TOOLCHAIN);

        let (gate, pass, note, code) = bench_verdict("debug", false);
        assert!(!gate);
        assert!(pass);
        assert!(note.is_some_and(|n| n.contains("debug")));
        assert_eq!(code, 0);
    }
}

#[cfg(test)]
mod catalog_parity_tests {
    use super::*;
    use clap::CommandFactory;
    use std::collections::BTreeSet;

    fn collect_leaves(cmd: &clap::Command, prefix: &str, out: &mut BTreeSet<String>) {
        let mut has_sub = false;
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if name == "help" && !prefix.is_empty() {
                continue;
            }
            has_sub = true;
            let full = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix} {name}")
            };
            collect_leaves(sub, &full, out);
        }
        if (!has_sub || !cmd.is_subcommand_required_set()) && !prefix.is_empty() && prefix != "help"
        {
            out.insert(prefix.to_owned());
        }
    }

    #[test]
    fn cli_subcommands_match_command_catalog_and_pack_refs() {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                let mut cli_leaves = BTreeSet::new();
                collect_leaves(&Cli::command(), "", &mut cli_leaves);

                let catalog_names: BTreeSet<String> = command_catalog::COMMAND_CATALOG
                    .iter()
                    .filter(|m| m.name != "schema <component>")
                    .map(|m| m.name.to_owned())
                    .collect();
                assert_eq!(
                    cli_leaves, catalog_names,
                    "Cli::command() leaf subcommands drifted from command_catalog::COMMAND_CATALOG"
                );

                let pack_paths: BTreeSet<&str> = agent_pack::pack_files()
                    .into_iter()
                    .map(|f| f.relative)
                    .collect();
                for meta in command_catalog::COMMAND_CATALOG {
                    assert!(
                        pack_paths.contains(meta.reference),
                        "command `{}` references missing pack file `{}`",
                        meta.name,
                        meta.reference
                    );
                }
            })
            .expect("spawn catalog parity thread")
            .join()
            .expect("catalog parity thread panicked");
    }
}
