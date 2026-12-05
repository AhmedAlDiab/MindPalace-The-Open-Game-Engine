//! Strict validation with structured, path-addressed errors.

use serde::Serialize;
use serde_json::Value;

use crate::{
    Camera2D, Components, EntityDef, SCENE_VERSION, Scene, ShapeKind, ShapeSdf, Transform,
};

/// One machine-readable validation problem.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ValidationError {
    pub file: String,
    pub path: String,
    pub code: String,
    pub message: String,
}

/// Aggregated result of validating a file.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ValidationReport {
    pub errors: Vec<ValidationError>,
    pub warnings: Vec<ValidationError>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    fn error(
        &mut self,
        file: &str,
        path: impl Into<String>,
        code: &str,
        message: impl Into<String>,
    ) {
        self.errors.push(ValidationError {
            file: file.to_owned(),
            path: path.into(),
            code: code.to_owned(),
            message: message.into(),
        });
    }
}

/// Parse and validate a scene, returning either the typed scene or a report.
///
/// `file` is echoed into every error so callers can aggregate many files.
pub fn validate_scene(file: &str, json: &str) -> Result<Scene, ValidationReport> {
    let mut report = ValidationReport::default();

    // Parse once as a Value so syntax errors get a clean `$` path.
    if let Err(error) = serde_json::from_str::<Value>(json) {
        report.error(file, "$", "INVALID_JSON", error.to_string());
        return Err(report);
    }

    let mut deserializer = serde_json::Deserializer::from_str(json);
    let typed = serde_path_to_error::deserialize::<_, Scene>(&mut deserializer);
    let scene = match typed {
        Ok(scene) => scene,
        Err(error) => {
            let path = dollar_path(&error.path().to_string());
            let message = error.inner().to_string();
            report.error(file, path, classify(&message), message);
            return Err(report);
        }
    };

    validate_scene_semantics(file, &scene, &mut report);
    if report.is_ok() {
        Ok(scene)
    } else {
        Err(report)
    }
}

/// Semantic checks that serde cannot express: ranges, finiteness, collisions.
pub fn validate_scene_semantics(file: &str, scene: &Scene, report: &mut ValidationReport) {
    if scene.version != SCENE_VERSION {
        report.error(
            file,
            "$.version",
            "UNSUPPORTED_VERSION",
            format!(
                "scene version {} is not supported (expected {})",
                scene.version, SCENE_VERSION
            ),
        );
    }

    if scene.name.trim().is_empty() {
        report.error(file, "$.name", "EMPTY_NAME", "scene name must not be empty");
    }

    if scene.canvas.width == 0 || scene.canvas.width > 16_384 {
        report.error(
            file,
            "$.canvas.width",
            "INVALID_CANVAS",
            format!("width {} is outside 1..=16384", scene.canvas.width),
        );
    }
    if scene.canvas.height == 0 || scene.canvas.height > 16_384 {
        report.error(
            file,
            "$.canvas.height",
            "INVALID_CANVAS",
            format!("height {} is outside 1..=16384", scene.canvas.height),
        );
    }
    check_color(
        file,
        "$.canvas.background",
        &scene.canvas.background,
        report,
    );

    if scene.root_entities.len() > 100_000 {
        report.error(
            file,
            "$.root_entities",
            "TOO_MANY_ENTITIES",
            format!(
                "{} entities exceeds the 100000 limit",
                scene.root_entities.len()
            ),
        );
        return;
    }

    let mut seen_ids = std::collections::BTreeSet::new();
    for (index, entity) in scene.root_entities.iter().enumerate() {
        let base = format!("$.root_entities[{index}]");
        if let Some(id) = entity.id {
            if !seen_ids.insert(id) {
                report.error(
                    file,
                    format!("{base}.id"),
                    "DUPLICATE_ID",
                    format!("entity id {id} is used more than once"),
                );
            }
        }
        validate_entity(file, &base, entity, report);
    }
}

fn validate_entity(file: &str, base: &str, entity: &EntityDef, report: &mut ValidationReport) {
    if let Some(name) = &entity.name {
        if name.trim().is_empty() {
            report.error(
                file,
                format!("{base}.name"),
                "EMPTY_NAME",
                "entity name must not be empty when present",
            );
        }
    }

    let Components {
        transform,
        camera_2d,
        shape_sdf,
    } = &entity.components;

    if let Some(transform) = transform {
        validate_transform(
            file,
            &format!("{base}.components.Transform"),
            transform,
            report,
        );
    }
    if let Some(camera) = camera_2d {
        validate_camera(file, &format!("{base}.components.Camera2D"), camera, report);
    }
    if let Some(shape) = shape_sdf {
        validate_shape(file, &format!("{base}.components.ShapeSdf"), shape, report);
    }
}

fn validate_transform(
    file: &str,
    base: &str,
    transform: &Transform,
    report: &mut ValidationReport,
) {
    for (field, value) in [
        ("x", transform.x),
        ("y", transform.y),
        ("rot", transform.rot),
        ("scale_x", transform.scale_x),
        ("scale_y", transform.scale_y),
    ] {
        check_finite(file, &format!("{base}.{field}"), value, report);
    }
    for (field, value) in [
        ("scale_x", transform.scale_x),
        ("scale_y", transform.scale_y),
    ] {
        if value.is_finite() && value == 0.0 {
            report.error(
                file,
                format!("{base}.{field}"),
                "ZERO_SCALE",
                "scale must be non-zero",
            );
        }
    }
}

fn validate_camera(file: &str, base: &str, camera: &Camera2D, report: &mut ValidationReport) {
    check_finite(file, &format!("{base}.x"), camera.x, report);
    check_finite(file, &format!("{base}.y"), camera.y, report);
    check_finite(file, &format!("{base}.zoom"), camera.zoom, report);
    if camera.zoom.is_finite() && camera.zoom <= 0.0 {
        report.error(
            file,
            format!("{base}.zoom"),
            "INVALID_ZOOM",
            "camera zoom must be greater than 0",
        );
    }
}

fn validate_shape(file: &str, base: &str, shape: &ShapeSdf, report: &mut ValidationReport) {
    let [width, height] = shape.size;
    check_finite(file, &format!("{base}.size[0]"), width, report);
    check_finite(file, &format!("{base}.size[1]"), height, report);

    if !(width.is_finite() && width > 0.0 && width <= 16_384.0) {
        report.error(
            file,
            format!("{base}.size[0]"),
            "INVALID_SIZE",
            "size width must be in 0..=16384",
        );
    }
    if !(height.is_finite() && height > 0.0 && height <= 16_384.0) {
        report.error(
            file,
            format!("{base}.size[1]"),
            "INVALID_SIZE",
            "size height must be in 0..=16384",
        );
    }

    if shape.shape == ShapeKind::Circle
        && width.is_finite()
        && height.is_finite()
        && (width - height).abs() > 1.0e-3
    {
        report.error(
            file,
            format!("{base}.size"),
            "CIRCLE_NOT_SQUARE",
            "circle shapes must have equal width and height",
        );
    }

    check_finite(
        file,
        &format!("{base}.corner_radius"),
        shape.corner_radius,
        report,
    );
    check_finite(
        file,
        &format!("{base}.border_width"),
        shape.border_width,
        report,
    );

    if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
        let limit = (width.min(height) * 0.5).max(0.0);
        if shape.corner_radius.is_finite()
            && (shape.corner_radius < 0.0 || shape.corner_radius > limit)
        {
            report.error(
                file,
                format!("{base}.corner_radius"),
                "INVALID_CORNER_RADIUS",
                format!("corner_radius must be in 0..={limit}"),
            );
        }
        if shape.border_width.is_finite()
            && (shape.border_width < 0.0 || shape.border_width > limit)
        {
            report.error(
                file,
                format!("{base}.border_width"),
                "INVALID_BORDER_WIDTH",
                format!("border_width must be in 0..={limit}"),
            );
        }
    }

    check_color(file, &format!("{base}.fill"), &shape.fill, report);
    check_color(file, &format!("{base}.border"), &shape.border, report);
}

fn check_finite(file: &str, path: &str, value: f32, report: &mut ValidationReport) {
    if !value.is_finite() {
        report.error(file, path, "NON_FINITE", "value must be finite");
    }
}

fn check_color(file: &str, path: &str, color: &[f32; 4], report: &mut ValidationReport) {
    for (index, channel) in color.iter().enumerate() {
        if !channel.is_finite() || !(0.0..=1.0).contains(channel) {
            report.error(
                file,
                format!("{path}[{index}]"),
                "INVALID_COLOR",
                "colour channels must be finite and in 0..=1",
            );
        }
    }
}

fn classify(message: &str) -> &'static str {
    if message.contains("unknown field") {
        "UNKNOWN_FIELD"
    } else if message.contains("missing field") {
        "MISSING_FIELD"
    } else if message.contains("invalid type") {
        "INVALID_TYPE"
    } else if message.contains("invalid value") {
        "INVALID_VALUE"
    } else if message.contains("duplicate field") {
        "DUPLICATE_FIELD"
    } else {
        "SCHEMA"
    }
}

fn dollar_path(path: &str) -> String {
    if path.is_empty() {
        "$".to_owned()
    } else if path.starts_with('[') {
        format!("${path}")
    } else {
        format!("$.{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_scene(shape: &str) -> String {
        format!(
            r#"{{
                "version": 1,
                "name": "demo",
                "canvas": {{ "width": 1080, "height": 2400 }},
                "root_entities": [
                    {{
                        "id": 1,
                        "components": {{
                            "Transform": {{ "x": 540.0, "y": 1200.0 }},
                            "ShapeSdf": {shape}
                        }}
                    }}
                ]
            }}"#
        )
    }

    #[test]
    fn valid_scene_passes() {
        let json = base_scene(
            r#"{ "shape": "rounded_rect", "size": [800.0, 500.0], "corner_radius": 32.0 }"#,
        );
        assert!(validate_scene("scene.json", &json).is_ok());
    }

    #[test]
    fn unknown_field_reports_path() {
        let json = base_scene(r#"{ "shape": "circle", "size": [100.0, 100.0], "typo": 1.0 }"#);
        let report = validate_scene("scene.json", &json).unwrap_err();
        assert_eq!(report.errors[0].code, "UNKNOWN_FIELD");
        assert!(
            report.errors[0]
                .path
                .contains("root_entities[0].components.ShapeSdf")
        );
    }

    #[test]
    fn negative_size_reports_invalid_size() {
        let json = base_scene(r#"{ "shape": "circle", "size": [-10.0, 100.0] }"#);
        let report = validate_scene("scene.json", &json).unwrap_err();
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "INVALID_SIZE" && error.path.ends_with("size[0]"))
        );
    }

    #[test]
    fn duplicate_ids_are_reported() {
        let json = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 10, "height": 10 },
            "root_entities": [ { "id": 4 }, { "id": 4 } ]
        }"#;
        let report = validate_scene("scene.json", json).unwrap_err();
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "DUPLICATE_ID")
        );
    }
}
