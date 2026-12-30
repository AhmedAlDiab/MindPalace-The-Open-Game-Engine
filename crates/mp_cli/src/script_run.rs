//! `mp script run`: execute a standalone `.luau` file or project script and print logs/errors.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, MAX_SIM_TICKS};
use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_VALIDATION, print_json_with};

/// Options for `mp script run`.
pub struct ScriptRunOptions {
    pub path: PathBuf,
    pub ticks: u64,
    pub seed: u64,
    pub scene: Option<PathBuf>,
    pub json: bool,
    pub verbose: bool,
}

/// Run a Luau script for `ticks` fixed ticks, draining `mp.log` lines and surfacing runtime errors.
pub fn run(opts: ScriptRunOptions) -> Result<u8, CliError> {
    if opts.ticks > MAX_SIM_TICKS {
        return fail_code(
            &opts,
            EXIT_VALIDATION,
            format!("--ticks {} exceeds maximum of {MAX_SIM_TICKS}", opts.ticks),
        );
    }

    let script_path = match resolve_script_path(&opts.path) {
        Ok(p) => p,
        Err(msg) => return fail_code(&opts, EXIT_ASSET, msg),
    };
    let source = match std::fs::read_to_string(&script_path) {
        Ok(s) => s,
        Err(err) => {
            return fail_code(
                &opts,
                EXIT_ASSET,
                format!("could not read script {}: {err}", script_path.display()),
            );
        }
    };

    let script_dir = script_path.parent().unwrap_or_else(|| Path::new("."));
    let project_root = mp_platform::assets::find_project_root(script_dir).or_else(|| {
        if opts.path.is_dir() && opts.path.join("mindpalace.toml").is_file() {
            Some(opts.path.clone())
        } else {
            None
        }
    });

    let cfg = mp_script::ScriptConfig {
        seed: opts.seed,
        root_dir: project_root
            .clone()
            .or_else(|| Some(script_dir.to_path_buf())),
        ..mp_script::ScriptConfig::default()
    };
    let name = script_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("main.luau");
    let plugin = mp_script::ScriptPlugin::from_source(name, source, cfg);

    let mut app = match build_app(
        project_root.as_deref(),
        opts.scene.as_deref(),
        opts.seed,
        &plugin,
    ) {
        Ok(a) => a,
        Err(msg) => return fail_code(&opts, EXIT_ASSET, msg),
    };

    let mut logs: Vec<String> = Vec::new();
    let mut error_count = 0u64;
    let mut first_error: Option<serde_json::Value> = None;

    app.emit_runtime_hook_logs_to(|line| logs.push(line.to_owned()));
    if let Some(err) = app.script_error() {
        error_count += 1;
        first_error = Some(json!({ "tick": 0, "message": err }));
    }

    for tick in 1..=opts.ticks {
        app.step();
        app.emit_runtime_hook_logs_to(|line| logs.push(line.to_owned()));
        if let Some(err) = app.script_error() {
            error_count += 1;
            if first_error.is_none() {
                first_error = Some(json!({ "tick": tick, "message": err }));
            }
        }
    }

    let ok = error_count == 0;
    if opts.json {
        let mut payload = json!({
            "ok": ok,
            "script": script_path.display().to_string(),
            "ticks": opts.ticks,
            "logs": logs,
            "error_count": error_count,
            "first_error": first_error,
        });
        if !ok {
            payload["exit_code"] = json!(EXIT_VALIDATION);
            payload["error"] = json!("script runtime error");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        for line in &logs {
            println!("{line}");
        }
        if let Some(err) = &first_error {
            eprintln!(
                "script error (tick {}): {}",
                err["tick"].as_u64().unwrap_or(0),
                err["message"].as_str().unwrap_or("unknown error")
            );
        }
    }

    Ok(if ok { 0 } else { EXIT_VALIDATION })
}

fn build_app(
    project_root: Option<&Path>,
    explicit_scene: Option<&Path>,
    seed: u64,
    plugin: &mp_script::ScriptPlugin,
) -> Result<GameApp, String> {
    if let Some(scene_path) = explicit_scene {
        let scene = crate::project::load_scene(scene_path).map_err(|e| e.message)?;
        let root = project_root
            .map(Path::to_path_buf)
            .unwrap_or_else(|| mp_platform::assets::project_root(scene_path));
        return GameApp::from_scene_with_source_and_plugin(
            scene,
            seed,
            Arc::new(FsAssetSource::new(root)),
            scene_path.to_path_buf(),
            plugin,
        )
        .map_err(|e| format!("failed to initialize runtime: {e}"));
    }
    if let Some(root) = project_root
        && let Ok(scene_path) = crate::project::resolve_scene(root)
    {
        let scene = crate::project::load_scene(&scene_path).map_err(|e| e.message)?;
        return GameApp::from_scene_with_source_and_plugin(
            scene,
            seed,
            Arc::new(FsAssetSource::new(root.to_path_buf())),
            scene_path,
            plugin,
        )
        .map_err(|e| format!("failed to initialize runtime: {e}"));
    }
    let empty_scene: mp_schema::Scene = serde_json::from_str(
        r#"{"version":1,"name":"script_run","canvas":{"width":360,"height":640,"background":[0.0,0.0,0.0,1.0]},"root_entities":[]}"#,
    )
    .map_err(|err| format!("failed to build empty scene: {err}"))?;
    GameApp::from_scene_with_plugin(empty_scene, seed, plugin)
        .map_err(|err| format!("failed to initialize runtime: {err}"))
}

fn resolve_script_path(input: &Path) -> Result<PathBuf, String> {
    if input.is_file() {
        let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext == "luau" || ext == "lua" {
            return Ok(input.to_path_buf());
        }
        return Err(format!("expected a .luau script file: {}", input.display()));
    }
    if input.is_dir() {
        if let Ok(manifest) = crate::manifest::Manifest::load(input)
            && let Some(entry) = manifest.scripting.entry.as_deref()
        {
            let candidate = input.join(entry);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        for rel in ["scripts/main.luau", "main.luau"] {
            let candidate = input.join(rel);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        return Err(format!("no Luau script found under {}", input.display()));
    }
    Err(format!("script or project not found: {}", input.display()))
}

fn fail_code(opts: &ScriptRunOptions, code: u8, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({ "ok": false, "exit_code": code, "error": message }),
            opts.verbose,
        );
        Ok(code)
    } else if code == EXIT_ASSET {
        Err(CliError::asset(message))
    } else {
        Err(CliError::validation(message))
    }
}
