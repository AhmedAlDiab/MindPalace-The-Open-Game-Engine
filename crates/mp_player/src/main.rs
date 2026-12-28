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
use mp_runtime::viewport::ViewportMode;
use mp_runtime::{GameApp, MAX_SIM_TICKS};
use mp_schema::validate_scene;
use serde::Deserialize;

const HOST_FILE: &str = "mp_host.json";
const DEFAULT_SCENE: &str = "scenes/main.scene.json";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct HostSettings {
    scene: String,
    seed: u64,
    quit_on_back: bool,
    script: Option<String>,
    viewport_mode: ViewportMode,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            scene: DEFAULT_SCENE.to_owned(),
            seed: 42,
            quit_on_back: false,
            script: None,
            viewport_mode: ViewportMode::default(),
        }
    }
}

fn parse_host_settings(text: &str) -> Result<HostSettings, String> {
    let settings: HostSettings = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if settings.script.is_some() {
        return Err(
            "unsupported field `script` in mp_host.json: headless mp_player is data-only (use `mp sim` for scripted projects)"
                .to_owned(),
        );
    }
    Ok(settings)
}

#[derive(Debug, PartialEq, Eq)]
struct PlayerArgs {
    root: PathBuf,
    ticks: u64,
    seed: Option<u64>,
    dump: Option<PathBuf>,
}

fn require_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    match args.next() {
        Some(value) if !value.is_empty() && (flag == "--path" || !value.starts_with("--")) => {
            Ok(value)
        }
        Some(value) if value.starts_with("--") => {
            Err(format!("{flag} requires a value (got flag `{value}`)"))
        }
        _ => Err(format!("{flag} requires a value")),
    }
}

fn parse_args<I: IntoIterator<Item = String>>(iter: I) -> Result<PlayerArgs, String> {
    let mut root = PathBuf::from(".");
    let mut ticks: u64 = 600;
    let mut seed: Option<u64> = None;
    let mut dump: Option<PathBuf> = None;

    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--path" => {
                let value = require_value(&mut args, "--path")?;
                root = PathBuf::from(value);
            }
            "--ticks" => {
                let value = require_value(&mut args, "--ticks")?;
                let parsed: u64 = value
                    .parse()
                    .map_err(|_| format!("invalid --ticks value `{value}`"))?;
                if parsed > MAX_SIM_TICKS {
                    return Err(format!(
                        "--ticks {parsed} exceeds maximum of {MAX_SIM_TICKS} ticks"
                    ));
                }
                ticks = parsed;
            }
            "--seed" => {
                let value = require_value(&mut args, "--seed")?;
                seed = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --seed value `{value}`"))?,
                );
            }
            "--dump-state" => {
                let value = require_value(&mut args, "--dump-state")?;
                dump = Some(PathBuf::from(value));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(PlayerArgs {
        root,
        ticks,
        seed,
        dump,
    })
}

fn main() -> ExitCode {
    let PlayerArgs {
        root,
        ticks,
        seed,
        dump,
    } = match parse_args(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("mp_player: {message}");
            return ExitCode::from(1);
        }
    };

    let mut settings = HostSettings::default();
    let host_path = root.join(HOST_FILE);
    if host_path.is_file() {
        match std::fs::read_to_string(&host_path)
            .map_err(|error| error.to_string())
            .and_then(|text| parse_host_settings(&text))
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
    if let Some(path) = dump
        && let Err(error) = std::fs::write(&path, app.canonical_state_string())
    {
        eprintln!("mp_player: could not write {}: {error}", path.display());
        return ExitCode::from(2);
    }
    println!(
        "{{\"ok\":true,\"tick\":{},\"seed\":{seed},\"state_hash\":\"{}\"}}",
        snapshot.tick, snapshot.state_hash
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_valid_arguments() {
        let parsed = parse_args(args(&[
            "--path",
            "demo",
            "--ticks",
            "120",
            "--seed",
            "99",
            "--dump-state",
            "state.json",
        ]))
        .unwrap();
        assert_eq!(parsed.root, PathBuf::from("demo"));
        assert_eq!(parsed.ticks, 120);
        assert_eq!(parsed.seed, Some(99));
        assert_eq!(parsed.dump, Some(PathBuf::from("state.json")));
    }

    #[test]
    fn rejects_missing_and_invalid_flag_values() {
        for bad in [
            vec!["--path"],
            vec!["--ticks"],
            vec!["--ticks", "abc"],
            vec!["--ticks", &(MAX_SIM_TICKS + 1).to_string()],
            vec!["--ticks", "--seed", "1"],
            vec!["--seed"],
            vec!["--seed", "nope"],
            vec!["--dump-state"],
            vec!["--dump-state", "--ticks", "10"],
            vec!["--unknown"],
        ] {
            assert!(parse_args(bad.into_iter().map(str::to_owned)).is_err());
        }
    }

    #[test]
    fn parses_documented_host_settings_and_rejects_script_field() {
        let parsed = parse_host_settings(
            r#"{"scene":"scenes/a.json","seed":7,"quit_on_back":true,"viewport_mode":"edge_to_edge"}"#,
        )
        .unwrap();
        assert_eq!(parsed.scene, "scenes/a.json");
        assert_eq!(parsed.seed, 7);
        assert!(parsed.quit_on_back);
        assert_eq!(parsed.viewport_mode, ViewportMode::EdgeToEdge);

        let script_err = parse_host_settings(r#"{"script":"scripts/main.luau"}"#).unwrap_err();
        assert!(
            script_err.contains("script"),
            "error must name unsupported field: {script_err}"
        );
        assert!(parse_host_settings(r#"{"viewport_mode":"stretch"}"#).is_err());
        assert!(parse_host_settings(r#"{"unknown":1}"#).is_err());
    }
}
