//! Project discovery and scene scaffolding shared by the `mp` subcommands.
//!
//! A "project" is a directory containing `mindpalace.toml`. Commands also
//! accept a direct path to a `.json` scene, which keeps `mp sim` useful in a
//! test or CI directory without a full scaffold.

use std::path::{Path, PathBuf};

use mp_schema::{
    Camera2D, Canvas, Components, EntityDef, SCENE_VERSION, SNAPSHOT_SCHEMA_URL, Scene, ShapeKind,
    ShapeSdf, Transform, validate_scene,
};

use crate::CliError;
use crate::manifest::{DEFAULT_SCENE, Manifest};

/// Resolve a user-supplied path (project directory or scene file) to a scene
/// file that exists.
pub fn resolve_scene(input: &Path) -> Result<PathBuf, CliError> {
    if input.is_file() {
        return Ok(input.to_path_buf());
    }
    if !input.exists() {
        return Err(CliError::asset(format!(
            "{} does not exist",
            input.display()
        )));
    }
    if !input.is_dir() {
        return Err(CliError::asset(format!(
            "{} is neither a scene file nor a directory",
            input.display()
        )));
    }

    let manifest_path = input.join("mindpalace.toml");
    if manifest_path.is_file() {
        let text = std::fs::read_to_string(&manifest_path).map_err(|error| {
            CliError::asset(format!(
                "could not read {}: {error}",
                manifest_path.display()
            ))
        })?;
        let manifest: Manifest = toml::from_str(&text).map_err(|error| {
            CliError::asset(format!("invalid {}: {error}", manifest_path.display()))
        })?;
        if let Some(main_scene) = manifest.project.main_scene {
            let candidate = input.join(main_scene);
            if candidate.is_file() {
                return Ok(candidate);
            }
            return Err(CliError::asset(format!(
                "{} points at {}, which does not exist",
                manifest_path.display(),
                candidate.display()
            )));
        }
    }

    let candidate = input.join(DEFAULT_SCENE);
    if candidate.is_file() {
        return Ok(candidate);
    }

    // Last resort: the single `*.scene.json` anywhere in the usual places.
    let mut found = Vec::new();
    for directory in [input.to_path_buf(), input.join("scenes")] {
        collect_scenes(&directory, &mut found);
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(CliError::asset(format!(
            "no scene found under {} (expected {DEFAULT_SCENE})",
            input.display()
        ))),
        _ => Err(CliError::asset(format!(
            "{} contains multiple scenes; pass one explicitly",
            input.display()
        ))),
    }
}

fn collect_scenes(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name.ends_with(".scene.json") || name == "scene.json" {
                out.push(path);
            }
        }
    }
}

/// Read and validate a scene file.
pub fn load_scene(path: &Path) -> Result<Scene, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::asset(format!("could not read {}: {error}", path.display())))?;
    validate_scene(&path.display().to_string(), &text).map_err(|report| {
        CliError::validation_with_report(format!("{} failed validation", path.display()), report)
    })
}

/// Write a starter project using the requested template.
pub fn scaffold_with_template(
    root: &Path,
    name: &str,
    template: Option<&str>,
) -> Result<(), CliError> {
    scaffold(root, name)?;
    match template.unwrap_or("empty") {
        "empty" => Ok(()),
        "2d-arcade" => scaffold_compiled_arcade(root, name),
        other => Err(CliError::asset(format!(
            "unknown template `{other}`; expected `empty` or `2d-arcade`"
        ))),
    }
}

/// Locate a compiled game binary by walking up from a project/scene path.
/// Returns `(project_root, cargo_package_name)` when `mp_runner` is present.
pub fn compiled_runner(input: &Path) -> Option<(PathBuf, String)> {
    let mut directory = if input.is_file() {
        input.parent()?.to_path_buf()
    } else {
        input.to_path_buf()
    };
    loop {
        let manifest = directory.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            if text.contains("mp_runner") {
                let package = text.lines().find_map(|line| {
                    let line = line.trim();
                    line.strip_prefix("name")
                        .and_then(|rest| rest.trim_start().strip_prefix('='))
                        .map(|rest| rest.trim().trim_matches('"').to_owned())
                })?;
                return Some((directory, package));
            }
        }
        if !directory.pop() {
            return None;
        }
    }
}

/// Write a complete starter project into `root`.
pub fn scaffold(root: &Path, name: &str) -> Result<(), CliError> {
    if root.exists() {
        let empty = std::fs::read_dir(root)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if !empty {
            return Err(CliError::asset(format!(
                "{} already exists and is not empty",
                root.display()
            )));
        }
    }

    std::fs::create_dir_all(root.join("scenes")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("schemas")).map_err(io_error)?;

    let manifest = format!(
        "[project]\nname = \"{name}\"\nmain_scene = \"{DEFAULT_SCENE}\"\n\n\
         [game]\nid = \"com.mindpalace.{package}\"\nversion = \"0.1.0\"\norientation = \"portrait\"\n\n\
         [features]\nads = false\nad_provider = \"admob\"\nbilling = false\nplay_games = false\n\n\
         [android]\nmin_sdk = 27\ntarget_sdk = 36\nversion_code = 1\nversion_name = \"0.1.0\"\n\n\
         [sim]\ndefault_seed = 42\n",
        package = name.to_ascii_lowercase().replace(' ', "-")
    );
    std::fs::write(root.join("mindpalace.toml"), manifest).map_err(io_error)?;

    let scene = starter_scene(name);
    let scene_json = serde_json::to_string_pretty(&scene)
        .map_err(|error| CliError::asset(format!("could not encode scene: {error}")))?;
    std::fs::write(root.join(DEFAULT_SCENE), format!("{scene_json}\n")).map_err(io_error)?;

    mp_tools::write_scene_schema(root.join("schemas/scene.schema.json"))
        .map_err(|error| CliError::asset(format!("could not write schema: {error}")))?;

    std::fs::write(root.join("AGENTS.md"), agents_md(name)).map_err(io_error)?;

    Ok(())
}

fn scaffold_compiled_arcade(root: &Path, name: &str) -> Result<(), CliError> {
    let source = root.join("src");
    std::fs::create_dir_all(&source).map_err(io_error)?;
    let package = name.to_ascii_lowercase().replace(' ', "-");
    let ident: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let ident = if ident.is_empty() {
        "Game".to_owned()
    } else {
        ident
    };
    let engine_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .join("crates")
        .to_string_lossy()
        .replace('\\', "/");
    let cargo = format!(
        "[package]\nname = \"{package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nmp_runner = {{ path = \"{engine_root}/mp_runner\" }}\nmp_runtime = {{ path = \"{engine_root}/mp_runtime\" }}\n"
    );
    std::fs::write(root.join("Cargo.toml"), cargo).map_err(io_error)?;
    let lib = format!(
        "use mp_runtime::{{GameApp, GamePlugin}};\n\n#[derive(Default)]\npub struct {ident};\n\nimpl GamePlugin for {ident} {{\n    fn register(&self, _app: &mut GameApp) {{\n        // Register custom components and FixedStage systems here.\n    }}\n}}\n"
    );
    std::fs::write(source.join("lib.rs"), lib).map_err(io_error)?;
    let crate_ident = package.replace('-', "_");
    let main = format!(
        "use {crate_ident}::{ident};\n\nfn main() -> std::process::ExitCode {{\n    mp_runner::host::run::<{ident}>()\n}}\n"
    );
    std::fs::write(source.join("main.rs"), main).map_err(io_error)?;
    Ok(())
}

fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(format!("I/O failed: {error}"))
}

/// A deterministic starter scene with a camera, a card and a draggable
/// `player` circle.
fn starter_scene(name: &str) -> Scene {
    let card = EntityDef {
        id: Some(1),
        name: Some("card".into()),
        components: Components {
            transform: Some(Transform {
                x: 540.0,
                y: 1050.0,
                ..Transform::default()
            }),
            camera_2d: None,
            shape_sdf: Some(ShapeSdf {
                shape: ShapeKind::RoundedRect,
                size: [880.0, 620.0],
                corner_radius: 56.0,
                fill: [0.16, 0.42, 0.86, 1.0],
                border: [0.93, 0.95, 1.0, 1.0],
                border_width: 6.0,
            }),
            ..Components::default()
        },
    };

    let orb = EntityDef {
        id: Some(2),
        name: Some("orb".into()),
        components: Components {
            transform: Some(Transform {
                x: 360.0,
                y: 1050.0,
                ..Transform::default()
            }),
            camera_2d: None,
            shape_sdf: Some(ShapeSdf {
                shape: ShapeKind::Circle,
                size: [220.0, 220.0],
                corner_radius: 110.0,
                fill: [0.99, 0.74, 0.23, 1.0],
                border: [1.0, 1.0, 1.0, 1.0],
                border_width: 0.0,
            }),
            ..Components::default()
        },
    };

    let player = EntityDef {
        id: Some(3),
        name: Some("player".into()),
        components: Components {
            transform: Some(Transform {
                x: 540.0,
                y: 1900.0,
                ..Transform::default()
            }),
            camera_2d: None,
            shape_sdf: Some(ShapeSdf {
                shape: ShapeKind::Circle,
                size: [180.0, 180.0],
                corner_radius: 90.0,
                fill: [0.98, 0.35, 0.42, 1.0],
                border: [1.0, 1.0, 1.0, 1.0],
                border_width: 0.0,
            }),
            ..Components::default()
        },
    };

    let camera = EntityDef {
        id: Some(4),
        name: Some("camera".into()),
        components: Components {
            transform: Some(Transform {
                x: 540.0,
                y: 1200.0,
                ..Transform::default()
            }),
            camera_2d: Some(Camera2D::centered_on(1080, 2400)),
            shape_sdf: None,
            ..Components::default()
        },
    };

    Scene {
        version: SCENE_VERSION,
        name: name.to_owned(),
        demo_motion: false,
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.03, 0.035, 0.06, 1.0],
        },
        root_entities: vec![camera, card, orb, player],
    }
}

fn agents_md(name: &str) -> String {
    format!(
        r#"# {name}

A MindPalace game project. The simulation is deterministic: every tick is
60 Hz and a seed fully determines a run.

## Commands

- `mp validate` — strict schema + semantic validation of the main scene.
- `mp sim --ticks 600 --seed 42 --json` — run the headless simulation and print
  the canonical `state_hash`.
- `mp snap --scene scenes/main.scene.json --tick 0 --out snap.png` — render a
  still frame.
- `mp preview` — open the desktop preview. Drag the red circle to move the
  `player` entity.

## Rules for agents

1. Scenes are strict JSON. Unknown fields are errors on purpose; never "fix" a
   typo by deleting validation.
2. Keep gameplay changes deterministic. Do not read the OS clock or entropy in
   simulation code.
3. Run `mp validate` and `mp sim` before declaring a change done.
4. The generated `schemas/scene.schema.json` is the editor contract; regenerate
   it with `mp new` if the schema changes.

Snapshot schema: {SNAPSHOT_SCHEMA_URL}
"#
    )
}
