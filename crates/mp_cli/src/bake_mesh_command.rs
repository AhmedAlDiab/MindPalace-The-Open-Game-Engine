//! `mp bake mesh`: host-only glTF 2.0 / GLB → `MPM1` binary mesh baker.

use std::path::{Component, Path, PathBuf};

use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json_with};

pub struct BakeMeshOptions {
    pub input: PathBuf,
    pub out: String,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeMeshOptions) -> Result<u8, CliError> {
    let rel_out = match validate_rel_out(&opts.out) {
        Ok(p) => p,
        Err(msg) => return fail(&opts, msg),
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let out_abs = cwd.join(&rel_out);
    let report = match mp_tools::bake_mesh::bake_mesh(&opts.input, &out_abs) {
        Ok(r) => r,
        Err(msg) => return fail(&opts, msg),
    };
    let rel_mesh = report
        .mesh_path
        .strip_prefix(&cwd)
        .unwrap_or(&report.mesh_path);
    let rel_meta = report
        .meta_path
        .strip_prefix(&cwd)
        .unwrap_or(&report.meta_path);
    let mesh_str = to_forward_slash(rel_mesh);
    let meta_str = to_forward_slash(rel_meta);
    if opts.json {
        print_json_with(
            &json!({
                "ok": true,
                "mesh_path": mesh_str,
                "meta_path": meta_str,
                "vertices": report.meta.vertices,
                "indices": report.meta.indices,
                "bounds_min": report.meta.bounds_min,
                "bounds_max": report.meta.bounds_max,
                "digest": report.meta.digest,
            }),
            opts.verbose,
        );
    } else {
        println!(
            "baked {} vertices / {} indices -> {mesh_str}",
            report.meta.vertices, report.meta.indices
        );
        println!("  {meta_str}");
    }
    Ok(0)
}

fn fail(opts: &BakeMeshOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error": message,
            }),
            opts.verbose,
        );
        Ok(EXIT_VALIDATION)
    } else {
        Err(CliError::validation(message))
    }
}

fn validate_rel_out(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("output path must not be empty".to_owned());
    }
    let bytes = trimmed.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let path = Path::new(trimmed);
    if path.is_absolute()
        || path.has_root()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive
    {
        return Err(format!("output path must be relative: {trimmed}"));
    }
    if path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(format!("output path must not escape workspace: {trimmed}"));
    }
    Ok(path.to_path_buf())
}

fn to_forward_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
