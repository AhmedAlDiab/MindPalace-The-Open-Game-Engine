//! Headless `mp_player` binary: loads `mp_host.json`, runs the simulation and
//! prints the canonical state hash. Useful in CI for data-only projects that
//! have no compiled Rust game binary.
//!
//! The library is `cdylib`-only (so workspace Fat LTO applies to the Android
//! build), so this binary repeats the small settings/scene loading instead of
//! linking the library.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use mp_platform::AssetSource;
use mp_runtime::GameApp;
use mp_schema::validate_scene;
use serde::Deserialize;

const HOST_FILE: &str = "mp_host.json";
const DEFAULT_SCENE: &str = "scenes/main.scene.json";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct HostSettings {
    scene: String,
    seed: u64,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            scene: DEFAULT_SCENE.to_owned(),
            seed: 42,
        }
    }
}

fn main() -> ExitCode {
    let mut root = PathBuf::from(".");
    let mut ticks: u64 = 600;
    let mut seed: Option<u64> = None;
    let mut dump: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--path" => {
                if let Some(value) = args.next() {
                    root = PathBuf::from(value);
                }
            }
            "--ticks" => {
                ticks = args.next().and_then(|v| v.parse().ok()).unwrap_or(600);
            }
            "--seed" => {
                seed = args.next().and_then(|v| v.parse().ok());
            }
            "--dump-state" => dump = args.next().map(PathBuf::from),
            other => {
                eprintln!("mp_player: unknown argument `{other}`");
                return ExitCode::from(1);
            }
        }
    }

    let mut settings = HostSettings::default();
    let host_path = root.join(HOST_FILE);
    if host_path.is_file() {
        match std::fs::read_to_string(&host_path)
            .and_then(|text| serde_json::from_str(&text).map_err(std::io::Error::other))
        {
            Ok(parsed) => settings = parsed,
            Err(error) => {
                eprintln!("mp_player: invalid {}: {error}", host_path.display());
                return ExitCode::from(1);
            }
        }
    }
    let seed = seed.unwrap_or(settings.seed);

    let source: Arc<dyn AssetSource> = Arc::new(mp_platform::FsAssetSource::new(root.clone()));
    let scene_path = Path::new(&settings.scene);
    let text = match source.read_string(scene_path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!(
                "mp_player: could not read {}: {error}",
                scene_path.display()
            );
            return ExitCode::from(2);
        }
    };
    let scene = match validate_scene(&settings.scene, &text) {
        Ok(scene) => scene,
        Err(report) => {
            eprintln!("mp_player: {} failed validation", settings.scene);
            for error in &report.errors {
                eprintln!("  {}: {}", error.path, error.message);
            }
            return ExitCode::from(1);
        }
    };
    let mut app = match GameApp::from_scene_with_source(scene, seed, source, scene_path) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("mp_player: {error}");
            return ExitCode::from(2);
        }
    };
    app.run_ticks(ticks);
    let snapshot = app.snapshot();
    if let Some(path) = dump {
        if let Err(error) = std::fs::write(&path, app.canonical_state_string()) {
            eprintln!("mp_player: could not write {}: {error}", path.display());
            return ExitCode::from(2);
        }
    }
    println!(
        "{{\"ok\":true,\"tick\":{},\"seed\":{seed},\"state_hash\":\"{}\"}}",
        snapshot.tick, snapshot.state_hash
    );
    ExitCode::SUCCESS
}
