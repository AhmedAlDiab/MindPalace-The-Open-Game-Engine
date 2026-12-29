//! `mp bake mesh`: host-only glTF 2.0 / GLB → `MPM2` (or legacy `MPM1`) baker
//! and `--inspect` binary auditor with triangle/vertex budget gates.

use std::path::{Component, Path, PathBuf};

use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_with};

/// Maximum JSON stdout size enforced for `--inspect --json`.
pub const MAX_INSPECT_JSON_BYTES: usize = 8_192;

pub struct BakeMeshOptions {
    pub input: PathBuf,
    pub out: Option<String>,
    pub inspect: bool,
    pub max_triangles: Option<u32>,
    pub max_vertices: Option<u32>,
    pub stats: bool,
    pub lods: u8,
    pub ktx2: bool,
    pub legacy_mpm1: bool,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeMeshOptions) -> Result<u8, CliError> {
    if opts.inspect {
        return run_inspect(&opts);
    }
    let Some(out_raw) = opts.out.as_deref() else {
        return fail_code(
            &opts,
            EXIT_ASSET,
            "missing required --out <path> (or pass --inspect)",
        );
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = mp_platform::assets::find_project_root(&cwd).unwrap_or(cwd);
    let rel_out = match validate_rel_out(&root, out_raw) {
        Ok(p) => p,
        Err(msg) => return fail(&opts, msg),
    };
    let out_abs = root.join(&rel_out);
    let bake_opts = mp_tools::bake_mesh::MeshBakeOptions {
        max_lods: opts
            .lods
            .clamp(1, mp_tools::bake_mesh::MAX_LOD_LEVELS as u8),
        compress_meshopt: !opts.legacy_mpm1,
        pack_ktx2: opts.ktx2,
        use_basis: true,
        legacy_mpm1: opts.legacy_mpm1,
    };
    let report =
        match mp_tools::bake_mesh::bake_mesh_with_options(&opts.input, &out_abs, &bake_opts) {
            Ok(r) => r,
            Err(msg) => return fail(&opts, msg),
        };
    let verts = report.meta.vertices as u32;
    let tris = (report.meta.indices / 3) as u32;
    if let Some(msg) = check_budgets(verts, tris, opts.max_vertices, opts.max_triangles) {
        return fail_budget(&opts, msg, verts, tris);
    }
    let rel_mesh = report
        .mesh_path
        .strip_prefix(&root)
        .unwrap_or(&report.mesh_path);
    let rel_meta = report
        .meta_path
        .strip_prefix(&root)
        .unwrap_or(&report.meta_path);
    let mesh_str = to_forward_slash(rel_mesh);
    let meta_str = to_forward_slash(rel_meta);
    if opts.json {
        let payload = if opts.stats {
            json!({
                "ok": true,
                "format": report.stats.format,
                "mesh_path": mesh_str,
                "meta_path": meta_str,
                "raw_bytes": report.stats.raw_bytes,
                "baked_bytes": report.stats.baked_bytes,
                "compression_ratio": report.stats.compression_ratio,
                "lods": report.stats.lods,
                "skin": report.stats.skin,
                "morphs": report.stats.morphs,
                "animations": report.stats.animations,
                "textures": report.stats.textures,
                "digest": report.stats.digest,
            })
        } else {
            json!({
                "ok": true,
                "format": report.meta.format,
                "mesh_path": mesh_str,
                "meta_path": meta_str,
                "vertices": report.meta.vertices,
                "indices": report.meta.indices,
                "bounds_min": report.meta.bounds_min,
                "bounds_max": report.meta.bounds_max,
                "digest": report.meta.digest,
            })
        };
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "baked {} ({}) {} vertices / {} indices -> {mesh_str}",
            report.meta.format, report.stats.baked_bytes, report.meta.vertices, report.meta.indices
        );
        println!("  {meta_str}");
        if opts.stats {
            println!(
                "  raw={} B baked={} B ratio={:.2}x lods={} joints={} morphs={} clips={} textures={}",
                report.stats.raw_bytes,
                report.stats.baked_bytes,
                report.stats.compression_ratio,
                report.stats.lods.len(),
                report.stats.skin.joints,
                report.stats.morphs.targets,
                report.stats.animations.clips,
                report.stats.textures.len()
            );
        }
    }
    Ok(0)
}

fn run_inspect(opts: &BakeMeshOptions) -> Result<u8, CliError> {
    let bytes = match std::fs::read(&opts.input) {
        Ok(b) => b,
        Err(err) => {
            return fail_code(
                opts,
                EXIT_ASSET,
                format!("could not read {}: {err}", opts.input.display()),
            );
        }
    };
    let report = match mp_tools::mesh_inspect::inspect_mpm2_bytes(&bytes) {
        Ok(r) => r,
        Err(err) => return fail_code(opts, EXIT_ASSET, err),
    };
    let sha256 = crate::checkpoint_command::sha256::hex(&bytes);
    if let Some(msg) = check_budgets(
        report.vertex_count,
        report.triangle_count,
        opts.max_vertices,
        opts.max_triangles,
    ) {
        return fail_budget(opts, msg, report.vertex_count, report.triangle_count);
    }
    if opts.json {
        let payload = json!({
            "ok": true,
            "sha256": sha256,
            "format": report.format,
            "version": report.version,
            "byte_size": report.byte_size,
            "vertex_count": report.vertex_count,
            "index_count": report.index_count,
            "triangle_count": report.triangle_count,
            "lod_count": report.lod_count,
            "submesh_count": report.submesh_count,
            "aabb_min": report.aabb_min,
            "aabb_max": report.aabb_max,
            "bounding_sphere_radius": report.bounding_sphere_radius,
            "has_normals": report.has_normals,
            "has_uvs": report.has_uvs,
            "has_tangents": report.has_tangents,
            "has_skinning": report.has_skinning,
            "degenerate_triangles": report.degenerate_triangles,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|e| CliError::asset(format!("failed to serialize metadata: {e}")))?;
        if !opts.verbose && encoded.len() > MAX_INSPECT_JSON_BYTES {
            return fail_code(opts, EXIT_ASSET, "inspect JSON exceeds 8192 byte ceiling");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "{} v{} ({} B) verts={} tris={} lods={} degen={} r={:.3} sha256={}",
            report.format,
            report.version,
            report.byte_size,
            report.vertex_count,
            report.triangle_count,
            report.lod_count,
            report.degenerate_triangles,
            report.bounding_sphere_radius,
            &sha256[..12.min(sha256.len())]
        );
    }
    Ok(0)
}

fn check_budgets(
    vertices: u32,
    triangles: u32,
    max_vertices: Option<u32>,
    max_triangles: Option<u32>,
) -> Option<String> {
    if let Some(limit) = max_triangles
        && triangles > limit
    {
        return Some(format!(
            "triangle budget exceeded: {triangles} > max_triangles {limit}"
        ));
    }
    if let Some(limit) = max_vertices
        && vertices > limit
    {
        return Some(format!(
            "vertex budget exceeded: {vertices} > max_vertices {limit}"
        ));
    }
    None
}

fn fail(opts: &BakeMeshOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    fail_code(opts, EXIT_VALIDATION, msg)
}

fn fail_code(opts: &BakeMeshOptions, code: u8, msg: impl Into<String>) -> Result<u8, CliError> {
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

fn fail_budget(
    opts: &BakeMeshOptions,
    msg: String,
    vertex_count: u32,
    triangle_count: u32,
) -> Result<u8, CliError> {
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_DIVERGENCE,
                "error": msg,
                "vertex_count": vertex_count,
                "triangle_count": triangle_count,
                "max_vertices": opts.max_vertices,
                "max_triangles": opts.max_triangles,
            }),
            opts.verbose,
        );
        Ok(EXIT_DIVERGENCE)
    } else {
        Err(CliError::divergence(msg))
    }
}

fn validate_rel_out(root: &Path, raw: &str) -> Result<PathBuf, String> {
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
    if trimmed.split(['/', '\\']).any(|part| part == "..") {
        return Err(format!("output path must not escape workspace: {trimmed}"));
    }
    let stem = trimmed.strip_suffix(".mesh").unwrap_or(trimmed);
    let mesh = format!("{stem}.mesh");
    let resolve = |name: &str| {
        mp_platform::assets::resolve_within(root, root, name)
            .map_err(|error| format!("output path escapes project root: {error}"))
    };
    resolve(trimmed)?;
    resolve(&format!("{mesh}.json"))?;
    resolve(&mesh)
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
