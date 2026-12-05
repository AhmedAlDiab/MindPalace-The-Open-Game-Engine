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

mod project;

use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, ExitCode};
use std::time::Instant;

use clap::{Parser, Subcommand};
use mp_core::Color;
use mp_render::{HeadlessRenderer, fit_viewport};
use mp_runtime::InputScript;
use mp_schema::{ValidationReport, validate_scene};
use serde_json::{Value, json};

/// Exit code for a scene or manifest that fails validation.
const EXIT_VALIDATION: u8 = 1;
/// Exit code for a missing/unreadable asset.
const EXIT_ASSET: u8 = 2;
/// Exit code for a simulation divergence.
const EXIT_DIVERGENCE: u8 = 3;
/// Exit code for a toolchain, GPU or render failure.
const EXIT_TOOLCHAIN: u8 = 4;

#[derive(Parser)]
#[command(
    name = "mp",
    version,
    about = "MindPalace: deterministic 2D game engine toolchain",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a new project with a scene, schema and AGENTS.md.
    New {
        /// Directory to create.
        path: PathBuf,
        /// Project name. Defaults to the directory name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Validate the main scene of a project (or a scene file).
    Validate {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Run the deterministic simulation.
    Sim {
        /// Number of 60 Hz ticks to run.
        #[arg(long, default_value_t = 600)]
        ticks: u64,
        /// Deterministic RNG seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// JSON replay script with pointer events.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Write the canonical state JSON to this file.
        #[arg(long = "dump-state")]
        dump_state: Option<PathBuf>,
        /// Fail with exit code 3 when `state_hash` differs from this value.
        #[arg(long)]
        expect: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Render one frame of a scene to a PNG file.
    Snap {
        /// Scene file to render.
        #[arg(long)]
        scene: PathBuf,
        /// Tick to simulate before rendering.
        #[arg(long, default_value_t = 0)]
        tick: u64,
        /// Deterministic RNG seed.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Output PNG path.
        #[arg(long, default_value = "snap.png")]
        out: PathBuf,
        /// Output width in pixels. Defaults to the scene canvas width.
        #[arg(long)]
        width: Option<u32>,
        /// Output height in pixels. Defaults to the scene canvas height.
        #[arg(long)]
        height: Option<u32>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Open the interactive desktop preview.
    Preview {
        /// Draw a 9:20 phone frame around the content.
        #[arg(long)]
        phone_frame: bool,
        /// WGSL file to load and hot reload.
        #[arg(long)]
        shader: Option<PathBuf>,
        /// Project directory or scene file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Check the Rust toolchain and the GPU.
    Doctor {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
}

/// A command failure carrying the process exit code it maps to.
pub struct CliError {
    pub code: u8,
    pub message: String,
    pub report: Option<ValidationReport>,
}

impl CliError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_VALIDATION,
            message: message.into(),
            report: None,
        }
    }

    pub fn validation_with_report(message: impl Into<String>, report: ValidationReport) -> Self {
        Self {
            code: EXIT_VALIDATION,
            message: message.into(),
            report: Some(report),
        }
    }

    pub fn asset(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_ASSET,
            message: message.into(),
            report: None,
        }
    }

    pub fn toolchain(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_TOOLCHAIN,
            message: message.into(),
            report: None,
        }
    }

    pub fn divergence(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_DIVERGENCE,
            message: message.into(),
            report: None,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::New { path, name } => cmd_new(&path, name),
        Command::Validate { json, path } => cmd_validate(&path, json),
        Command::Sim {
            ticks,
            seed,
            input,
            dump_state,
            expect,
            json,
            path,
        } => cmd_sim(
            &path,
            ticks,
            seed,
            input.as_deref(),
            dump_state.as_deref(),
            expect.as_deref(),
            json,
        ),
        Command::Snap {
            scene,
            tick,
            seed,
            out,
            width,
            height,
            json,
        } => cmd_snap(&scene, tick, seed, &out, width, height, json),
        Command::Preview {
            phone_frame,
            shader,
            path,
        } => cmd_preview(&path, phone_frame, shader.as_deref()),
        Command::Doctor { json } => cmd_doctor(json),
    };

    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            if let Some(report) = &error.report {
                print_validation_text(report);
            }
            eprintln!("mp: {}", error.message);
            ExitCode::from(error.code)
        }
    }
}

fn cmd_new(path: &Path, name: Option<String>) -> Result<u8, CliError> {
    let project_name = name.unwrap_or_else(|| {
        path.file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("game")
            .to_owned()
    });
    project::scaffold(path, &project_name)?;
    println!("created {} (project `{}`)", path.display(), project_name);
    println!("next: mp validate {}", path.display());
    Ok(0)
}

fn cmd_validate(path: &Path, json_output: bool) -> Result<u8, CliError> {
    let scene_path = project::resolve_scene(path)?;
    let text = std::fs::read_to_string(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let file = scene_path.display().to_string();

    match validate_scene(&file, &text) {
        Ok(scene) => {
            if json_output {
                print_json(&json!({
                    "ok": true,
                    "file": file,
                    "version": scene.version,
                    "entities": scene.root_entities.len(),
                    "canvas": {
                        "width": scene.canvas.width,
                        "height": scene.canvas.height,
                    },
                }));
            } else {
                println!(
                    "{file}: ok ({} entities, {}x{})",
                    scene.root_entities.len(),
                    scene.canvas.width,
                    scene.canvas.height
                );
            }
            Ok(0)
        }
        Err(report) => {
            if json_output {
                print_json(&json!({
                    "ok": false,
                    "file": file,
                    "errors": report.errors,
                    "warnings": report.warnings,
                }));
            } else {
                print_validation_text(&report);
                eprintln!("{file}: {} error(s)", report.errors.len());
            }
            Ok(EXIT_VALIDATION)
        }
    }
}

fn cmd_sim(
    path: &Path,
    ticks: u64,
    seed: u64,
    input: Option<&Path>,
    dump_state: Option<&Path>,
    expect: Option<&str>,
    json_output: bool,
) -> Result<u8, CliError> {
    let scene_path = project::resolve_scene(path)?;
    let scene = match project::load_scene(&scene_path) {
        Ok(scene) => scene,
        Err(error) => {
            if json_output {
                if let Some(report) = &error.report {
                    print_json(&json!({
                        "ok": false,
                        "file": scene_path.display().to_string(),
                        "errors": report.errors,
                        "warnings": report.warnings,
                    }));
                    return Ok(EXIT_VALIDATION);
                }
            }
            return Err(error);
        }
    };

    let script = match input {
        Some(input_path) => {
            let text = std::fs::read_to_string(input_path).map_err(|error| {
                CliError::asset(format!(
                    "could not read input script {}: {error}",
                    input_path.display()
                ))
            })?;
            let script: InputScript = serde_json::from_str(&text).map_err(|error| {
                CliError::asset(format!(
                    "invalid input script {}: {error}",
                    input_path.display()
                ))
            })?;
            Some(script)
        }
        None => None,
    };

    let started = Instant::now();
    let mut app = project::build_app(scene, seed)?;
    if let Some(script) = script {
        app.set_input_script(script);
    }
    app.run_ticks(ticks);
    let snapshot = app.snapshot();
    let canonical = app.canonical_state_string();
    let elapsed = started.elapsed();

    if let Some(dump_path) = dump_state {
        if let Some(parent) = dump_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    CliError::asset(format!("could not create {}: {error}", parent.display()))
                })?;
            }
        }
        std::fs::write(dump_path, canonical.as_bytes()).map_err(|error| {
            CliError::asset(format!("could not write {}: {error}", dump_path.display()))
        })?;
    }

    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    if json_output {
        print_json(&json!({
            "ok": true,
            "file": scene_path.display().to_string(),
            "tick": snapshot.tick,
            "time_seconds": snapshot.time_seconds,
            "state_hash": snapshot.state_hash,
            "entities": snapshot.entities.len(),
            "seed": seed,
            "elapsed_ms": (elapsed_ms * 1000.0).round() / 1000.0,
        }));
    } else {
        println!("tick        {}", snapshot.tick);
        println!("entities    {}", snapshot.entities.len());
        println!("state_hash  {}", snapshot.state_hash);
        println!("elapsed     {elapsed_ms:.3} ms");
    }

    if let Some(expected) = expect {
        if !expected.eq_ignore_ascii_case(&snapshot.state_hash) {
            return Err(CliError::divergence(format!(
                "state_hash {} does not match expected {}",
                snapshot.state_hash, expected
            )));
        }
    }
    Ok(0)
}

fn cmd_snap(
    scene_path: &Path,
    tick: u64,
    seed: u64,
    out: &Path,
    width: Option<u32>,
    height: Option<u32>,
    json_output: bool,
) -> Result<u8, CliError> {
    let scene = project::load_scene(scene_path)?;
    let (canvas_width, canvas_height) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = width.unwrap_or(canvas_width);
    let height = height.unwrap_or(canvas_height);
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(CliError::validation(format!(
            "snapshot size {width}x{height} is outside 1..=16384"
        )));
    }

    let mut app = project::build_app(scene, seed)?;
    app.run_ticks(tick);

    let mut renderer = HeadlessRenderer::new(width, height)
        .map_err(|error| CliError::toolchain(error.to_string()))?;

    let clear = {
        let linear = app.clear_color_linear();
        Color::new(linear[0], linear[1], linear[2], linear[3])
    };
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
    let rgba = renderer
        .read_rgba()
        .map_err(|error| CliError::toolchain(error.to_string()))?;

    // Use the actual top-left pixel as the background reference: the clear
    // colour round-trips through sRGB encoding and may differ by one unit.
    let background = [rgba[0], rgba[1], rgba[2], rgba[3]];
    let stats = mp_tools::pixel_stats(&rgba, background);
    if stats.non_background == 0 || stats.distinct_colours <= 1 {
        return Err(CliError::toolchain(format!(
            "rendered frame is blank ({width}x{height}, hash side: {} entities)",
            app.snapshot().entities.len()
        )));
    }

    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|error| CliError::asset(format!("could not write {}: {error}", out.display())))?;

    let info = renderer.adapter_info();
    if json_output {
        print_json(&json!({
            "ok": true,
            "scene": scene_path.display().to_string(),
            "out": out.display().to_string(),
            "width": width,
            "height": height,
            "tick": app.tick(),
            "entities": app.snapshot().entities.len(),
            "non_background_pixels": stats.non_background,
            "distinct_colours": stats.distinct_colours,
            "state_hash": app.snapshot().state_hash,
            "adapter": info.name,
            "backend": format!("{:?}", info.backend),
        }));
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

fn cmd_preview(path: &Path, phone_frame: bool, shader: Option<&Path>) -> Result<u8, CliError> {
    let scene_path = project::resolve_scene(path)?;
    let scene = project::load_scene(&scene_path)?;
    let title = format!("MindPalace — {}", scene.name);
    mp_desktop::run(mp_desktop::PreviewOptions {
        title,
        scene,
        scene_path,
        phone_frame,
        shader_path: shader.map(Path::to_path_buf),
    })
    .map_err(|error| CliError::toolchain(error.to_string()))?;
    Ok(0)
}

fn cmd_doctor(json_output: bool) -> Result<u8, CliError> {
    let rustc = command_version("rustc");
    let cargo = command_version("cargo");
    let android_home = std::env::var("ANDROID_HOME")
        .ok()
        .or_else(|| std::env::var("ANDROID_SDK_ROOT").ok());
    let android_ndk = std::env::var("ANDROID_NDK_HOME").ok();

    let gpu = match HeadlessRenderer::new(8, 8) {
        Ok(renderer) => {
            let info = renderer.adapter_info();
            json!({
                "name": info.name,
                "backend": format!("{:?}", info.backend),
                "device_type": format!("{:?}", info.device_type),
                "driver": info.driver,
                "driver_info": info.driver_info,
                "vendor": info.vendor,
                "device": info.device,
            })
        }
        Err(error) => json!({ "error": error.to_string() }),
    };

    let ok = gpu.get("error").is_none() && rustc.is_some();

    let report = json!({
        "ok": ok,
        "mp_version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "rustc": rustc,
        "cargo": cargo,
        "android_home": android_home,
        "android_ndk_home": android_ndk,
        "gpu": gpu,
    });

    if json_output {
        print_json(&report);
    } else {
        println!("mp          {}", env!("CARGO_PKG_VERSION"));
        println!(
            "platform    {} / {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        println!("rustc       {}", rustc.as_deref().unwrap_or("NOT FOUND"));
        println!("cargo       {}", cargo.as_deref().unwrap_or("NOT FOUND"));
        println!(
            "android sdk {}",
            android_home.as_deref().unwrap_or("not configured")
        );
        println!(
            "android ndk {}",
            android_ndk.as_deref().unwrap_or("not configured")
        );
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
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON values are serialisable")
    );
}
