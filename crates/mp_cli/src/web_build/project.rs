//! Project preflight for web builds: manifest, Cargo, scripts, scene, assets.

use std::fs;
use std::path::{Path, PathBuf};

use super::assets;
use super::error::{ErrorClass, Failure};

pub(crate) struct ProjectPlan {
    pub(crate) root: PathBuf,
    pub(crate) package: String,
    pub(crate) out_name: String,
    pub(crate) scene: String,
    pub(crate) assets: Vec<String>,
    pub(crate) asset_bytes: u64,
    pub(crate) storage_bytes: u64,
    pub(crate) manifest: mp_web::BundleManifest,
    pub(crate) required_bindgen: String,
}

pub(crate) fn preflight(path: &Path) -> Result<ProjectPlan, Failure> {
    let (root, manifest) = crate::manifest::Manifest::find(path)
        .map_err(|error| Failure::new(ErrorClass::Project, error.message))?;
    for (name, enabled) in [
        ("scripting", manifest.features.scripting),
        ("ads", manifest.features.ads),
        ("billing", manifest.features.billing),
        ("play_games", manifest.features.play_games),
    ] {
        if enabled {
            return Err(Failure::new(
                ErrorClass::Project,
                format!(
                    "mindpalace.toml enables features.{name}, but the web host is scriptless and \
                     does not support monetization or play services"
                ),
            ));
        }
    }
    if manifest.scripting.entry.is_some() {
        return Err(Failure::new(
            ErrorClass::Project,
            "mindpalace.toml sets scripting.entry, but the web host is scriptless",
        ));
    }
    if !manifest.ads.levelplay.adapters.is_empty() {
        return Err(Failure::new(
            ErrorClass::Project,
            "mindpalace.toml configures ads.levelplay.adapters, which the web host does not support",
        ));
    }
    super::fs_walk::scan_scripts(&root)?;

    let cargo_path = root.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("{} is required for web builds", cargo_path.display()),
        ));
    }
    let cargo = crate::cargo_manifest::CargoManifest::read(&cargo_path)
        .map_err(|error| Failure::new(ErrorClass::Project, error.message))?;
    if !cargo.is_cdylib() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "{} must build a cdylib `[lib] crate-type = [\"cdylib\"]`",
                cargo_path.display()
            ),
        ));
    }
    let package = cargo
        .package
        .as_ref()
        .map(|package| package.name.clone())
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Project,
                format!("{} must declare [package] name", cargo_path.display()),
            )
        })?;
    if package.is_empty()
        || !package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "Cargo package name `{package}` must contain only ASCII letters, digits, '-' or '_'"
            ),
        ));
    }
    let out_name = package.replace('-', "_");
    let Some(first) = out_name.chars().next() else {
        return Err(Failure::new(
            ErrorClass::Project,
            "Cargo package name is empty",
        ));
    };
    if !(first.is_ascii_alphabetic() || first == '_')
        || !out_name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("Cargo package name `{package}` cannot form a safe wasm output name"),
        ));
    }
    if crate::rust_tools::owning_lockfile(&root).is_none() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "Cargo.lock is required for web builds under {}; run `cargo generate-lockfile`",
                root.display()
            ),
        ));
    }

    let project_id = manifest.game.id.clone().ok_or_else(|| {
        Failure::new(
            ErrorClass::Project,
            "mindpalace.toml [game] id is required for web builds",
        )
    })?;
    if project_id.is_empty()
        || project_id.len() > 128
        || !project_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "game.id `{project_id}` is not web-safe (expected 1..=128 ASCII letters, digits, '.', '_' or '-')"
            ),
        ));
    }

    let scene_ref = manifest
        .project
        .main_scene
        .as_deref()
        .unwrap_or(crate::manifest::DEFAULT_SCENE);
    let relative =
        mp_platform::assets::resolve_within(&root, &root, scene_ref).map_err(|error| {
            Failure::new(
                ErrorClass::Project,
                format!("project.main_scene `{scene_ref}`: {error}"),
            )
        })?;
    let scene_text = relative.to_str().ok_or_else(|| {
        Failure::new(
            ErrorClass::Project,
            format!("project.main_scene `{scene_ref}` is not valid UTF-8"),
        )
    })?;
    let scene = scene_text.replace('\\', "/");
    if let Err(error) = mp_web::validate_bundle_path(&scene) {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("project.main_scene `{scene_ref}` is not a valid bundle path: {error}"),
        ));
    }
    if assets::is_reserved(&scene, &out_name) {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!("main scene path `{scene}` collides with a generated web bundle file"),
        ));
    }
    let scene_path = root.join(&scene);
    let scene_meta = fs::symlink_metadata(&scene_path).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("main scene {} is missing: {error}", scene_path.display()),
        )
    })?;
    if scene_meta.file_type().is_symlink() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("main scene {} must not be a symlink", scene_path.display()),
        ));
    }
    if !scene_meta.is_file() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!("main scene {} must be a regular file", scene_path.display()),
        ));
    }
    let scene_len = scene_meta.len();
    if let Err(error) = crate::project::load_scene(&scene_path) {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "main scene {} failed validation: {}",
                scene_path.display(),
                error.message
            ),
        ));
    }

    let inventory = assets::inventory(&root, &out_name, &scene, scene_len)?;
    let bundle_manifest = mp_web::BundleManifest {
        format: mp_web::MANIFEST_FORMAT,
        project_id,
        scene: scene.clone(),
        seed: manifest
            .sim
            .as_ref()
            .map(|sim| sim.default_seed)
            .unwrap_or(42),
        scripting: false,
        ads: false,
        billing: false,
        play_games: false,
        backend: mp_web::WebBackend::Auto,
        assets: inventory.assets.clone(),
    };
    if let Err(error) = bundle_manifest.validate(&mp_web::WebOptions::default()) {
        let class = if error.contains("project_id") || error.contains("scene") {
            ErrorClass::Project
        } else {
            ErrorClass::Assets
        };
        return Err(Failure::new(
            class,
            format!("generated web manifest is invalid: {error}"),
        ));
    }
    let required_bindgen = super::bindgen_resolve::resolve_required_version(&root)?;
    Ok(ProjectPlan {
        root,
        package,
        out_name,
        scene,
        assets: inventory.assets,
        asset_bytes: inventory.asset_bytes,
        storage_bytes: inventory.storage_bytes,
        manifest: bundle_manifest,
        required_bindgen,
    })
}
