//! Project discovery and scene scaffolding shared by the `mp` subcommands.
//!
//! A "project" is a directory containing `mindpalace.toml`. Commands also
//! accept a direct path to a `.json` scene, which keeps `mp sim` useful in a
//! test or CI directory without a full scaffold.

use std::path::{Path, PathBuf};

use mp_schema::{
    Camera2D, Canvas, Components, EntityDef, SCENE_VERSION, Scene, ShapeKind, ShapeSdf, Transform,
    validate_scene,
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
        let manifest = Manifest::load(input)?;
        if let Some(main_scene) = manifest.project.main_scene {
            let relative = mp_platform::assets::resolve_within(input, Path::new(""), &main_scene)
                .map_err(|error| {
                CliError::validation(format!("project.main_scene: {error}"))
            })?;
            let candidate = input.join(relative);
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

    let contained = |name: &str| {
        mp_platform::assets::resolve_within(input, Path::new(""), name)
            .map(|p| input.join(p))
            .map_err(|e| CliError::validation(e.to_string()))
    };
    let candidate = contained(DEFAULT_SCENE)?;
    if candidate.is_file() {
        return Ok(candidate);
    }

    // Last resort: the single `*.scene.json` anywhere in the usual places.
    let mut found = Vec::new();
    for directory in [input.to_path_buf(), contained("scenes")?] {
        collect_scenes(&directory, &mut found);
    }
    match found.len() {
        1 => contained(
            &found[0]
                .strip_prefix(input)
                .map_err(|e| CliError::validation(e.to_string()))?
                .to_string_lossy(),
        ),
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

/// Files a generated project must never commit.
pub const GITIGNORE: &str = "\
# Build output
target/
android/.gradle/
android/build/
android/app/build/
android/local.properties

# Signing material: keep the key and its passwords out of git
android/keystore.properties
*.jks
*.keystore

# Local CLI undo snapshots
.mindpalace/
";

/// Read and validate a scene file.
pub fn load_scene(path: &Path) -> Result<Scene, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::asset(format!("could not read {}: {error}", path.display())))?;
    validate_scene(&path.display().to_string(), &text).map_err(|report| {
        CliError::validation_with_report(format!("{} failed validation", path.display()), report)
    })
}

pub use crate::runner::compiled_runner;

/// Write a complete starter project into `root`.
pub fn scaffold(root: &Path, name: &str) -> Result<(), CliError> {
    if name.chars().any(char::is_control) {
        return Err(CliError::validation(
            "project name must not contain control characters",
        ));
    }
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
        "[project]\nname = {name}\nmain_scene = \"{DEFAULT_SCENE}\"\n\n\
         [game]\nid = \"{app_id}\"\nversion = \"0.1.0\"\norientation = \"portrait\"\n\n\
         [features]\nads = false\nad_provider = \"admob\"\nbilling = false\nplay_games = false\n\n\
         [android]\nmin_sdk = 27\ntarget_sdk = 36\nversion_code = 1\nversion_name = \"0.1.0\"\n\
         # icon_foreground = \"assets/icon.png\"\n# icon_background = \"#1B1E28\"\n\n\
         [sim]\ndefault_seed = 42\n",
        app_id = crate::scaffold::app_id(name),
        name = toml::Value::String(name.to_owned()),
    );
    toml::from_str::<crate::manifest::Manifest>(&manifest)
        .map_err(|error| CliError::validation(format!("generated manifest is invalid: {error}")))?;
    std::fs::write(root.join("mindpalace.toml"), manifest).map_err(io_error)?;

    let scene = starter_scene(name);
    let scene_json = serde_json::to_string_pretty(&scene)
        .map_err(|error| CliError::asset(format!("could not encode scene: {error}")))?;
    std::fs::write(root.join(DEFAULT_SCENE), format!("{scene_json}\n")).map_err(io_error)?;

    mp_tools::write_scene_schema(root.join("schemas/scene.schema.json"))
        .map_err(|error| CliError::asset(format!("could not write schema: {error}")))?;

    std::fs::write(root.join("AGENTS.md"), agents_md(name)).map_err(io_error)?;
    crate::agent_pack::write_skill_pack(root)?;
    std::fs::write(root.join(".gitignore"), GITIGNORE).map_err(io_error)?;

    Ok(())
}

fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(format!("I/O failed: {error}"))
}

/// A deterministic starter scene with a camera, a card and a draggable
/// `player` circle. Shared by every data-only template (`empty`, `2d-arcade`)
/// and asserted against the locked 600-tick hash in `scaffold_baseline`.
pub(crate) fn starter_scene(name: &str) -> Scene {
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
                z_layer: 0.0,
                shape: ShapeKind::RoundedRect,
                size: [880.0, 620.0],
                corner_radius: 56.0,
                fill: [0.16, 0.42, 0.86, 1.0],
                border: [0.93, 0.95, 1.0, 1.0],
                border_width: 6.0,
                shadow_feather: 0.0,
                shadow_offset: [0.0, 0.0],
                shadow_strength: 0.0,
                clip_rect: None,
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
                z_layer: 0.0,
                shape: ShapeKind::Circle,
                size: [220.0, 220.0],
                corner_radius: 110.0,
                fill: [0.99, 0.74, 0.23, 1.0],
                border: [1.0, 1.0, 1.0, 1.0],
                border_width: 0.0,
                shadow_feather: 0.0,
                shadow_offset: [0.0, 0.0],
                shadow_strength: 0.0,
                clip_rect: None,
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
                z_layer: 0.0,
                shape: ShapeKind::Circle,
                size: [180.0, 180.0],
                corner_radius: 90.0,
                fill: [0.98, 0.35, 0.42, 1.0],
                border: [1.0, 1.0, 1.0, 1.0],
                border_width: 0.0,
                shadow_feather: 0.0,
                shadow_offset: [0.0, 0.0],
                shadow_strength: 0.0,
                clip_rect: None,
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
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.03, 0.035, 0.06, 1.0],
        },
        root_entities: vec![camera, card, orb, player],
    }
}

fn agents_md(name: &str) -> String {
    crate::agent_pack::ROOT_AGENTS_TEMPLATE
        .replace("{name}", name)
        .replace("{SNAPSHOT_SCHEMA_URL}", mp_schema::SNAPSHOT_SCHEMA_URL)
}
