//! Semantic validator for declarative `.scene3d.json` documents.

use std::collections::BTreeSet;

use super::{MAX_LOCAL_LIGHTS_3D, SCENE3D_VERSION, Scene3d};
use crate::ValidationReport;
use crate::validate::is_safe_relative_asset;

/// Maximum number of entities allowed in one `.scene3d.json` document.
pub const MAX_SCENE_3D_ENTITIES: usize = 100_000;

fn check_finite(report: &mut ValidationReport, file: &str, path: &str, values: &[f32]) {
    if values.iter().any(|v| !v.is_finite()) {
        report.error(file, path, "NON_FINITE", "must contain only finite numbers");
    }
}

fn is_nonzero_vec3(v: [f32; 3]) -> bool {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 1e-12
}

/// Parse and semantically validate a `.scene3d.json` document.
pub fn validate_scene_3d(file: &str, json: &str) -> Result<Scene3d, ValidationReport> {
    let mut report = ValidationReport::default();
    let scene: Scene3d = match serde_json::from_str(json) {
        Ok(s) => s,
        Err(err) => {
            report.error(file, "$", "INVALID_JSON", err.to_string());
            return Err(report);
        }
    };
    if scene.version != SCENE3D_VERSION {
        report.error(
            file,
            "$.version",
            "INVALID_VERSION",
            format!("expected version {SCENE3D_VERSION}, got {}", scene.version),
        );
    }
    check_finite(&mut report, file, "$.clear", &scene.clear);
    check_finite(&mut report, file, "$.camera.eye", &scene.camera.eye);
    check_finite(&mut report, file, "$.camera.target", &scene.camera.target);
    check_finite(&mut report, file, "$.camera.up", &scene.camera.up);
    if !is_nonzero_vec3(scene.camera.up) {
        report.error(file, "$.camera.up", "ZERO_VECTOR", "must be non-zero");
    }
    if !scene.camera.near.is_finite() || scene.camera.near <= 0.0 {
        report.error(
            file,
            "$.camera.near",
            "INVALID_CLIP",
            "must be finite and > 0",
        );
    }
    if !scene.camera.far.is_finite() || scene.camera.far <= scene.camera.near {
        report.error(
            file,
            "$.camera.far",
            "INVALID_CLIP",
            "must be finite and > near",
        );
    }
    match (scene.camera.fov_deg, scene.camera.ortho_half_h) {
        (Some(fov), None) if !fov.is_finite() || !(1.0..=175.0).contains(&fov) => {
            report.error(
                file,
                "$.camera.fov_deg",
                "INVALID_FOV",
                "must be in 1.0..=175.0",
            );
        }
        (None, Some(hh)) if !hh.is_finite() || hh <= 0.0 => {
            report.error(
                file,
                "$.camera.ortho_half_h",
                "INVALID_ORTHO",
                "must be finite and > 0",
            );
        }
        (Some(_), Some(_)) => {
            report.error(
                file,
                "$.camera",
                "CONFLICTING_PROJECTION",
                "specify either fov_deg or ortho_half_h, not both",
            );
        }
        _ => {}
    }
    check_finite(&mut report, file, "$.light.dir", &scene.light.dir);
    if !is_nonzero_vec3(scene.light.dir) {
        report.error(file, "$.light.dir", "ZERO_VECTOR", "must be non-zero");
    }
    check_finite(&mut report, file, "$.light.color", &scene.light.color);
    check_finite(&mut report, file, "$.light.ambient", &scene.light.ambient);
    if !scene.light.intensity.is_finite() || scene.light.intensity < 0.0 {
        report.error(
            file,
            "$.light.intensity",
            "INVALID_LIGHT",
            "must be finite and >= 0",
        );
    }

    let local_count = scene.point_lights.len() + scene.spot_lights.len();
    if local_count > MAX_LOCAL_LIGHTS_3D {
        report.error(
            file,
            "$",
            "TOO_MANY_LIGHTS",
            format!("combined point + spot lights ({local_count}) exceeds {MAX_LOCAL_LIGHTS_3D}"),
        );
    }
    for (i, pl) in scene.point_lights.iter().enumerate() {
        let base = format!("$.point_lights[{i}]");
        check_finite(&mut report, file, &format!("{base}.pos"), &pl.pos);
        check_finite(&mut report, file, &format!("{base}.color"), &pl.color);
        if !pl.intensity.is_finite() || pl.intensity < 0.0 {
            report.error(
                file,
                format!("{base}.intensity"),
                "INVALID_LIGHT",
                "must be finite and >= 0",
            );
        }
        if !pl.range.is_finite() || pl.range <= 0.0 {
            report.error(
                file,
                format!("{base}.range"),
                "INVALID_LIGHT",
                "must be finite and > 0",
            );
        }
    }
    for (i, sl) in scene.spot_lights.iter().enumerate() {
        let base = format!("$.spot_lights[{i}]");
        check_finite(&mut report, file, &format!("{base}.pos"), &sl.pos);
        check_finite(&mut report, file, &format!("{base}.dir"), &sl.dir);
        if !is_nonzero_vec3(sl.dir) {
            report.error(
                file,
                format!("{base}.dir"),
                "ZERO_VECTOR",
                "must be non-zero",
            );
        }
        check_finite(&mut report, file, &format!("{base}.color"), &sl.color);
        if !sl.intensity.is_finite() || sl.intensity < 0.0 {
            report.error(
                file,
                format!("{base}.intensity"),
                "INVALID_LIGHT",
                "must be finite and >= 0",
            );
        }
        if !sl.range.is_finite() || sl.range <= 0.0 {
            report.error(
                file,
                format!("{base}.range"),
                "INVALID_LIGHT",
                "must be finite and > 0",
            );
        }
        let valid_cones = sl.inner_deg.is_finite()
            && sl.outer_deg.is_finite()
            && sl.inner_deg > 0.0
            && sl.outer_deg < 90.0
            && sl.inner_deg <= sl.outer_deg;
        if !valid_cones {
            report.error(
                file,
                base,
                "INVALID_SPOT_CONE",
                "must satisfy 0 < inner_deg <= outer_deg < 90",
            );
        }
    }

    if scene.entities.len() > MAX_SCENE_3D_ENTITIES {
        report.error(
            file,
            "$.entities",
            "TOO_MANY_ENTITIES",
            format!(
                "{} entities exceeds the {MAX_SCENE_3D_ENTITIES} limit",
                scene.entities.len()
            ),
        );
    } else {
        let mut seen_ids = BTreeSet::new();
        for (i, entity) in scene.entities.iter().enumerate() {
            let base = format!("$.entities[{i}]");
            if entity.id.trim().is_empty() {
                report.error(file, format!("{base}.id"), "EMPTY_ID", "must not be empty");
            } else if !seen_ids.insert(entity.id.as_str()) {
                report.error(
                    file,
                    format!("{base}.id"),
                    "DUPLICATE_ID",
                    format!("duplicate entity id `{}`", entity.id),
                );
            }
            check_finite(
                &mut report,
                file,
                &format!("{base}.transform.pos"),
                &entity.transform.pos,
            );
            check_finite(
                &mut report,
                file,
                &format!("{base}.transform.rot_deg"),
                &entity.transform.rot_deg,
            );
            check_finite(
                &mut report,
                file,
                &format!("{base}.transform.scale"),
                &entity.transform.scale,
            );
            check_finite(
                &mut report,
                file,
                &format!("{base}.mesh.color"),
                &entity.mesh.color,
            );
            if !entity.mesh.alpha_cutoff.is_finite()
                || !(0.0..=1.0).contains(&entity.mesh.alpha_cutoff)
            {
                report.error(
                    file,
                    format!("{base}.mesh.alpha_cutoff"),
                    "INVALID_MATERIAL",
                    "must be finite and in 0.0..=1.0",
                );
            }
            if !entity.mesh.specular_exponent.is_finite() || entity.mesh.specular_exponent < 0.0 {
                report.error(
                    file,
                    format!("{base}.mesh.specular_exponent"),
                    "INVALID_MATERIAL",
                    "must be finite and >= 0",
                );
            }
            if !entity.mesh.specular_strength.is_finite() || entity.mesh.specular_strength < 0.0 {
                report.error(
                    file,
                    format!("{base}.mesh.specular_strength"),
                    "INVALID_MATERIAL",
                    "must be finite and >= 0",
                );
            }
            if !is_safe_relative_asset(&entity.mesh.src) {
                report.error(
                    file,
                    format!("{base}.mesh.src"),
                    "UNSAFE_PATH",
                    "must be a safe relative path",
                );
            }
            if let Some(ref tex) = entity.mesh.texture
                && !is_safe_relative_asset(tex)
            {
                report.error(
                    file,
                    format!("{base}.mesh.texture"),
                    "UNSAFE_PATH",
                    "must be a safe relative path",
                );
            }
        }
    }
    if report.errors.is_empty() {
        Ok(scene)
    } else {
        Err(report)
    }
}
