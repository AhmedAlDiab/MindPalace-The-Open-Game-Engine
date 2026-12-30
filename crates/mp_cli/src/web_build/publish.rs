//! Output path resolution, staging, manifest emission, and atomic publish.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::error::{ErrorClass, Failure};
use super::project::ProjectPlan;

pub(crate) struct BundleMetrics {
    pub(crate) wasm_bytes: u64,
    pub(crate) bundle_bytes: u64,
    pub(crate) bundle_file_count: usize,
}

pub(crate) fn create_stage(parent: &Path) -> Result<PathBuf, Failure> {
    fs::create_dir_all(parent).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!(
                "could not create output parent {}: {error}",
                parent.display()
            ),
        )
    })?;
    let pid = std::process::id();
    for attempt in 0..64 {
        let stage = parent.join(format!(".mp-web-stage-{pid}-{attempt}"));
        match fs::create_dir(&stage) {
            Ok(()) => return Ok(stage),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!(
                        "could not create staging directory {}: {error}",
                        stage.display()
                    ),
                ));
            }
        }
    }
    Err(Failure::new(
        ErrorClass::Publish,
        format!(
            "could not create a unique staging directory in {}",
            parent.display()
        ),
    ))
}

pub(crate) fn finish_stage(
    stage: &Path,
    root: &Path,
    plan: &ProjectPlan,
    wasm_bytes: u64,
    portal: super::portal::PortalTarget,
    no_shell: bool,
    compress_assets: bool,
) -> Result<BundleMetrics, Failure> {
    debug_assert!(
        plan.out_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "invalid out_name charset: {}",
        plan.out_name
    );
    let options = mp_web::WebOptions::default();
    if let Err(error) = plan.manifest.validate(&options) {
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
    let max_bytes = u64::try_from(options.max_total_asset_bytes).unwrap_or(u64::MAX);
    if plan.assets.len() > options.max_assets || plan.storage_bytes > max_bytes {
        return Err(Failure::new(
            ErrorClass::Assets,
            "project asset inventory exceeds web bundle limits",
        ));
    }
    let mut asset_paths = plan.assets.clone();
    asset_paths.sort();
    let mut staged_manifest = plan.manifest.clone();
    let mut manifest_assets = Vec::with_capacity(asset_paths.len());
    for asset in &asset_paths {
        let source = super::fs_walk::join_segments(root, asset);
        let should_gz = compress_assets && asset.to_ascii_lowercase().ends_with(".rgba");
        if should_gz
            && let Ok(raw) = fs::read(&source)
            && {
                let gz = super::gzip::compress(&raw);
                if gz.len() < raw.len() {
                    let gz_name = format!("{asset}.gz");
                    let destination = super::fs_walk::join_segments(stage, &gz_name);
                    if let Some(parent) = destination.parent() {
                        fs::create_dir_all(parent).map_err(|error| {
                            Failure::new(
                                ErrorClass::Publish,
                                format!("could not create directory for `{gz_name}`: {error}"),
                            )
                        })?;
                    }
                    fs::write(&destination, gz).map_err(|error| {
                        Failure::new(
                            ErrorClass::Publish,
                            format!("could not write `{gz_name}`: {error}"),
                        )
                    })?;
                    manifest_assets.push(gz_name);
                    true
                } else {
                    false
                }
            }
        {
            continue;
        }
        let destination = super::fs_walk::join_segments(stage, asset);
        match fs::symlink_metadata(&destination) {
            Ok(_) => {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("asset `{asset}` collides with a generated web bundle file"),
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!("could not inspect destination for `{asset}`: {error}"),
                ));
            }
        }
        copy_asset(&source, &destination, asset)?;
        manifest_assets.push(asset.clone());
    }
    manifest_assets.sort();
    staged_manifest.assets = manifest_assets;
    let manifest_text = serde_json::to_string_pretty(&staged_manifest).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not serialize web manifest: {error}"),
        )
    })?;
    let manifest_path = stage.join(mp_web::DEFAULT_MANIFEST_PATH);
    fs::write(&manifest_path, format!("{manifest_text}\n")).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write {}: {error}", manifest_path.display()),
        )
    })?;
    if let Some(bridge) = portal.bridge_js() {
        let portal_path = stage.join("portal.js");
        fs::write(&portal_path, bridge).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not write {}: {error}", portal_path.display()),
            )
        })?;
    }
    if !no_shell {
        let portal_tags = portal.html_script_tags();
        let html = super::html::render_multifile_html(
            mp_web::DEFAULT_CANVAS_ID,
            &plan.out_name,
            &portal_tags,
        );
        portal.verify_external_urls(&html)?;
        let html_path = stage.join("index.html");
        fs::write(&html_path, html).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not write {}: {error}", html_path.display()),
            )
        })?;
    }
    let (bundle_bytes, bundle_file_count) = super::fs_walk::stage_inventory(stage)?;
    portal.verify_submission_limits(bundle_file_count, bundle_bytes)?;
    Ok(BundleMetrics {
        wasm_bytes,
        bundle_bytes,
        bundle_file_count,
    })
}

fn copy_asset(source: &Path, destination: &Path, asset: &str) -> Result<(), Failure> {
    let meta = fs::symlink_metadata(source).map_err(|error| {
        Failure::new(
            ErrorClass::Assets,
            format!("could not inspect asset `{asset}`: {error}"),
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!("asset `{asset}` is not a regular file"),
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not create directory for `{asset}`: {error}"),
            )
        })?;
    }
    let mut source_file = fs::File::open(source).map_err(|error| {
        Failure::new(
            ErrorClass::Assets,
            format!("could not read asset `{asset}`: {error}"),
        )
    })?;
    let mut destination_file = fs::File::create(destination).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write asset `{asset}`: {error}"),
        )
    })?;
    let copied = std::io::copy(&mut source_file, &mut destination_file).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not copy asset `{asset}`: {error}"),
        )
    })?;
    if copied != meta.len() {
        return Err(Failure::new(
            ErrorClass::Publish,
            format!(
                "asset `{asset}` size changed while copying ({copied} != {})",
                meta.len()
            ),
        ));
    }
    Ok(())
}

pub(crate) fn commit_stage(stage: &Path, target: &Path) -> Result<(), Failure> {
    super::publish_recover::recover_backup(target);
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!("output path {} is not a real directory", target.display()),
                ));
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return fs::rename(stage, target).map_err(|error| {
                Failure::new(
                    ErrorClass::Publish,
                    format!(
                        "could not publish web bundle to {}: {error}",
                        target.display()
                    ),
                )
            });
        }
        Err(error) => {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "could not inspect output path {}: {error}",
                    target.display()
                ),
            ));
        }
    }
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Publish,
                format!("output path {} has no parent directory", target.display()),
            )
        })?;
    let pid = std::process::id();
    let mut backup = None;
    for attempt in 0..64 {
        let candidate = parent.join(format!(".mp-web-backup-{pid}-{attempt}"));
        if fs::symlink_metadata(&candidate).is_err() {
            backup = Some(candidate);
            break;
        }
    }
    let backup = backup.ok_or_else(|| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not reserve a backup path in {}", parent.display()),
        )
    })?;
    fs::rename(target, &backup).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!(
                "could not move existing output {} aside: {error}",
                target.display()
            ),
        )
    })?;
    if let Err(error) = fs::rename(stage, target) {
        let restored = fs::rename(&backup, target);
        return Err(Failure::new(
            ErrorClass::Publish,
            match restored {
                Ok(()) => format!(
                    "could not publish web bundle to {}: {error}",
                    target.display()
                ),
                Err(restore_error) => format!(
                    "could not publish web bundle to {}: {error}; restore of previous output failed: {restore_error}",
                    target.display()
                ),
            },
        ));
    }
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}
