//! `mp script run`: execute a standalone `.luau` file or project script and print logs/errors.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, MAX_SIM_TICKS, replay::Replay};
use serde_json::{Value, json};

use crate::diagnostic::{parse_date, read_input_script};
use crate::{CliError, EXIT_ASSET, EXIT_VALIDATION, print_json_with};

/// Maximum serialized `--json` payload for ordinary (non-`--verbose`) runs.
pub const MAX_SCRIPT_RUN_JSON_BYTES: usize = 32 * 1024;

/// Options for `mp script run`.
pub struct ScriptRunOptions {
    pub path: PathBuf,
    pub ticks: u64,
    pub seed: Option<u64>,
    /// Optional replay JSON input forwarded to the scripted run.
    pub input: Option<PathBuf>,
    /// Optional maximum number of log lines retained in the output.
    pub logs_max: Option<usize>,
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

    let input_script = match opts.input.as_deref().map(read_input_script).transpose() {
        Ok(script) => script,
        Err(err) => return fail_code(&opts, err.code, err.message),
    };

    let script_dir = script_path.parent().unwrap_or_else(|| Path::new("."));
    let project_root = mp_platform::assets::find_project_root(script_dir).or_else(|| {
        if opts.path.is_dir() && opts.path.join("mindpalace.toml").is_file() {
            Some(opts.path.clone())
        } else {
            None
        }
    });
    let manifest = project_root
        .as_deref()
        .and_then(|root| crate::manifest::Manifest::load(root).ok());
    let sim = manifest.as_ref().and_then(|manifest| manifest.sim.as_ref());
    let seed = opts
        .seed
        .or_else(|| input_script.as_ref().and_then(|script| script.seed))
        .or_else(|| sim.map(|sim| sim.default_seed))
        .unwrap_or(0);
    let date = match parse_date(
        input_script
            .as_ref()
            .and_then(|script| script.date.as_deref())
            .or_else(|| sim.and_then(|sim| sim.default_date.as_deref())),
    ) {
        Ok(date) => date,
        Err(err) => return fail_code(&opts, err.code, err.message),
    };

    let cfg = mp_script::ScriptConfig {
        seed,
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
        seed,
        &plugin,
    ) {
        Ok(a) => a,
        Err(msg) => return fail_code(&opts, EXIT_ASSET, msg),
    };

    app.set_utc_date_override(Some(date));

    let retain_limit = (opts.json && !opts.verbose).then_some(MAX_SCRIPT_RUN_JSON_BYTES);
    let mut collector = LogCollector::new(retain_limit, opts.logs_max);
    let mut replay = Replay::new(&mut app, input_script);
    let mut error_count = 0u64;
    let mut first_error: Option<Value> = None;

    app.emit_runtime_hook_logs_to(|line| collector.push(line));
    if let Some(err) = app.script_error() {
        error_count += 1;
        first_error = Some(json!({ "tick": 0, "message": err }));
    }

    for tick in 1..=opts.ticks {
        replay.step(&mut app);
        app.emit_runtime_hook_logs_to(|line| collector.push(line));
        if let Some(err) = app.script_error() {
            error_count += 1;
            if first_error.is_none() {
                first_error = Some(json!({ "tick": tick, "message": err }));
            }
        }
    }

    let ok = error_count == 0;
    let LogCollector {
        mut lines,
        mut truncated,
        total,
        ..
    } = collector;
    if opts.json {
        if retain_limit.is_some() {
            truncated = trim_logs_for_json(
                &script_path,
                opts.ticks,
                &mut lines,
                total,
                truncated,
                error_count,
                &first_error,
            );
        }
        let payload = build_payload(
            &script_path,
            opts.ticks,
            &lines,
            total,
            truncated,
            error_count,
            &first_error,
        );
        print_json_with(&payload, opts.verbose);
    } else {
        for line in &lines {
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

struct LogCollector {
    lines: Vec<String>,
    total: u64,
    truncated: bool,
    retained_bytes: usize,
    byte_limit: Option<usize>,
    line_limit: Option<usize>,
}

impl LogCollector {
    fn new(byte_limit: Option<usize>, line_limit: Option<usize>) -> Self {
        Self {
            lines: Vec::new(),
            total: 0,
            truncated: false,
            retained_bytes: 0,
            byte_limit,
            line_limit,
        }
    }

    fn push(&mut self, line: &str) {
        self.total = self.total.saturating_add(1);
        if self.truncated {
            return;
        }
        if let Some(limit) = self.line_limit
            && self.lines.len() >= limit
        {
            self.truncated = true;
            return;
        }
        let Some(limit) = self.byte_limit else {
            self.lines.push(line.to_owned());
            return;
        };
        let cost = escaped_pretty_entry_bytes(line);
        if self.retained_bytes.saturating_add(cost) > limit {
            self.truncated = true;
            return;
        }
        self.retained_bytes = self.retained_bytes.saturating_add(cost);
        self.lines.push(line.to_owned());
    }
}

fn escaped_pretty_entry_bytes(line: &str) -> usize {
    serde_json::to_string(line)
        .map(|encoded| encoded.len().saturating_add(8))
        .unwrap_or(usize::MAX)
}

fn build_payload(
    script: &Path,
    ticks: u64,
    logs: &[String],
    total_logs: u64,
    logs_truncated: bool,
    error_count: u64,
    first_error: &Option<Value>,
) -> Value {
    let ok = error_count == 0;
    let logs = serde_json::to_value(logs).unwrap_or_else(|_| json!([]));
    let mut payload = json!({
        "ok": ok,
        "script": script.display().to_string(),
        "ticks": ticks,
        "logs": logs,
        "logs_truncated": logs_truncated,
        "total_logs": total_logs,
        "error_count": error_count,
        "first_error": first_error,
    });
    if !ok {
        payload["exit_code"] = json!(EXIT_VALIDATION);
        payload["error"] = json!("script runtime error");
    }
    payload
}

fn formatted_payload_bytes(payload: &Value) -> usize {
    let mut total = serde_json::to_string_pretty(payload)
        .map(|text| text.len().saturating_add(1))
        .unwrap_or(usize::MAX);
    // `print_json_with` injects this metadata line when manifest defaults were
    // used; reserve enough space that the cap can never wrap our payload.
    if crate::manifest::defaults_used() {
        total = total.saturating_add(32);
    }
    total
}

fn trim_logs_for_json(
    script: &Path,
    ticks: u64,
    lines: &mut Vec<String>,
    total_logs: u64,
    collection_truncated: bool,
    error_count: u64,
    first_error: &Option<Value>,
) -> bool {
    let fits = |candidate: &[String], truncated: bool| {
        let payload = build_payload(
            script,
            ticks,
            candidate,
            total_logs,
            truncated,
            error_count,
            first_error,
        );
        formatted_payload_bytes(&payload) <= MAX_SCRIPT_RUN_JSON_BYTES
    };
    if fits(lines, collection_truncated) {
        return collection_truncated;
    }
    let max_kept = if collection_truncated {
        lines.len()
    } else {
        lines.len().saturating_sub(1)
    };
    let mut lo = 0usize;
    let mut hi = max_kept;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(&lines[..mid], true) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lines.truncate(lo);
    true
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
