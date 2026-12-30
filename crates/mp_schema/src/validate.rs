//! Strict validation with structured, path-addressed errors.

use serde::Serialize;
use serde_json::Value;

#[path = "validate_effects.rs"]
mod effects;
#[path = "validate_tilemap.rs"]
mod tilemap;
#[path = "validate_ui.rs"]
mod ui;

use crate::{
    Camera2D, Collider2d, ColliderShape2d, Components, EntityDef, NineSlice, SCENE_VERSION, Scene,
    ShapeKind, ShapeSdf, SpriteRenderer, TextMsdf, Transform,
};

/// One machine-readable validation problem.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ValidationError {
    /// File.
    pub file: String,
    /// Path.
    pub path: String,
    /// Code.
    pub code: String,
    /// Message.
    pub message: String,
    /// Self-explaining fix hint (filled by tooling, omitted when empty so
    /// existing consumers are unaffected).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

/// Maximum number of diagnostics in the errors list, including the truncation marker.
pub const MAX_ERRORS: usize = 256;

/// Aggregated result of validating a file.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ValidationReport {
    /// Errors.
    pub errors: Vec<ValidationError>,
    /// Warnings.
    pub warnings: Vec<ValidationError>,
}

impl ValidationReport {
    /// Return `true` if success flag.
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// Truncated.
    pub fn truncated(&self) -> bool {
        self.errors.len() >= MAX_ERRORS && self.errors[MAX_ERRORS - 1].code == "TOO_MANY_ERRORS"
    }

    /// Error.
    pub fn error(
        &mut self,
        file: &str,
        path: impl Into<String>,
        code: &str,
        message: impl Into<String>,
    ) {
        if self.errors.len() >= MAX_ERRORS {
            if !self.truncated() {
                self.errors.truncate(MAX_ERRORS - 1);
                self.errors.push(ValidationError {
                    file: file.to_owned(),
                    path: "$".into(),
                    code: "TOO_MANY_ERRORS".into(),
                    message: format!("Showing the first {} errors", MAX_ERRORS - 1),
                    hint: String::new(),
                });
            }
            return;
        }
        self.errors.push(ValidationError {
            file: file.to_owned(),
            path: path.into(),
            code: code.to_owned(),
            message: message.into(),
            hint: String::new(),
        });
    }

    /// Record a non-fatal validation warning, capped at [`MAX_ERRORS`].
    pub fn warning(
        &mut self,
        file: &str,
        path: impl Into<String>,
        code: &str,
        message: impl Into<String>,
    ) {
        if self.warnings.len() >= MAX_ERRORS {
            if self.warnings[MAX_ERRORS - 1].code != "TOO_MANY_WARNINGS" {
                self.warnings.truncate(MAX_ERRORS - 1);
                self.warnings.push(ValidationError {
                    file: file.to_owned(),
                    path: "$".into(),
                    code: "TOO_MANY_WARNINGS".into(),
                    message: format!("Showing the first {} warnings", MAX_ERRORS - 1),
                    hint: String::new(),
                });
            }
            return;
        }
        self.warnings.push(ValidationError {
            file: file.to_owned(),
            path: path.into(),
            code: code.to_owned(),
            message: message.into(),
            hint: String::new(),
        });
    }
}

/// Parse and validate a scene, returning the typed scene alongside any non-fatal warnings.
///
/// `file` is echoed into every error and warning so callers can aggregate many files.
pub fn validate_scene_with_warnings(
    file: &str,
    json: &str,
) -> Result<(Scene, Vec<ValidationError>), ValidationReport> {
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
        Ok((scene, report.warnings))
    } else {
        Err(report)
    }
}

/// Parse and validate a scene, returning either the typed scene or a report.
///
/// `file` is echoed into every error so callers can aggregate many files.
pub fn validate_scene(file: &str, json: &str) -> Result<Scene, ValidationReport> {
    validate_scene_with_warnings(file, json).map(|(scene, _)| scene)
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
    if let Some(doc) = &scene.ui {
        ui::validate_ui(file, doc, report);
    }

    let total_entities = scene
        .instances
        .iter()
        .fold(scene.root_entities.len(), |acc, table| {
            acc.saturating_add(table.rows.len())
        });
    if total_entities > 100_000 {
        report.error(
            file,
            "$.root_entities",
            "TOO_MANY_ENTITIES",
            format!("{total_entities} entities exceeds the 100000 limit"),
        );
    } else {
        let mut seen_ids = std::collections::BTreeSet::new();
        let mut seen_camera = false;
        let mut seen_camera_3d = false;
        for (index, entity) in scene.root_entities.iter().enumerate() {
            let base = format!("$.root_entities[{index}]");
            if entity.components.camera_2d.is_some() && std::mem::replace(&mut seen_camera, true) {
                report.error(
                    file,
                    format!("{base}.components.Camera2D"),
                    "DUPLICATE_CAMERA",
                    "at most one Camera2D is allowed",
                );
            }
            if entity.components.camera_3d.is_some() && std::mem::replace(&mut seen_camera_3d, true)
            {
                report.error(
                    file,
                    format!("{base}.components.Camera3D"),
                    "DUPLICATE_CAMERA",
                    "at most one Camera3D is allowed",
                );
            }
            if entity.id == Some(u64::MAX) {
                report.error(
                    file,
                    format!("{base}.id"),
                    "ID_RESERVED",
                    format!(
                        "entity id {} is reserved by the automatic id allocator",
                        u64::MAX
                    ),
                );
            } else if let Some(id) = entity.id
                && id > crate::MAX_EXACT_SCRIPT_ID
            {
                report.error(
                    file,
                    format!("{base}.id"),
                    "ID_TOO_LARGE",
                    format!(
                        "entity id {id} exceeds MAX_EXACT_SCRIPT_ID ({})",
                        crate::MAX_EXACT_SCRIPT_ID
                    ),
                );
            }
            if let Some(id) = entity.id
                && !seen_ids.insert(id)
            {
                report.error(
                    file,
                    format!("{base}.id"),
                    "DUPLICATE_ID",
                    format!("entity id {id} is used more than once"),
                );
            }
            validate_entity(file, &base, entity, report);
        }
    }
    effects::validate_effects(file, scene, report);
    crate::prefabs::validate_prefabs(file, scene, report);
    crate::hierarchy::validate(file, scene, report);
}

pub(crate) fn validate_entity(
    file: &str,
    base: &str,
    entity: &EntityDef,
    report: &mut ValidationReport,
) {
    if let Some(name) = &entity.name
        && name.trim().is_empty()
    {
        report.error(
            file,
            format!("{base}.name"),
            "EMPTY_NAME",
            "entity name must not be empty when present",
        );
    }

    let Components {
        transform,
        camera_2d,
        shape_sdf,
        sprite_renderer,
        nine_slice,
        text_msdf,
        collider,
        tilemap: tm,
        material_2d,
        mesh_3d,
        camera_3d,
        custom,
        ..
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
    if let Some(sprite) = sprite_renderer {
        validate_sprite(
            file,
            &format!("{base}.components.SpriteRenderer"),
            sprite,
            report,
        );
    }
    if let Some(nine) = nine_slice {
        validate_nine_slice(file, &format!("{base}.components.NineSlice"), nine, report);
    }
    if let Some(text) = text_msdf {
        validate_text(file, &format!("{base}.components.TextMsdf"), text, report);
    }
    if let Some(collider) = collider {
        validate_collider(
            file,
            &format!("{base}.components.Collider2d"),
            collider,
            report,
        );
    }
    if let Some(tm) = tm {
        tilemap::validate_tilemap(file, &format!("{base}.components.Tilemap"), tm, report);
    }
    if let Some(mat) = material_2d {
        crate::material::validate_material(
            file,
            &format!("{base}.components.Material2d"),
            mat,
            report,
        );
    }
    if let Some(mesh) = mesh_3d {
        crate::hybrid_3d::validate_mesh_3d(
            file,
            &format!("{base}.components.Mesh3D"),
            mesh,
            report,
        );
    }
    if let Some(cam) = camera_3d {
        crate::hybrid_3d::validate_camera_3d(
            file,
            &format!("{base}.components.Camera3D"),
            cam,
            report,
        );
    }
    if let Some(custom) = custom {
        crate::custom::validate_custom(file, &format!("{base}.components.Custom"), custom, report);
    }
}

/// Colliders must have finite, strictly positive extents and a live layer.
fn validate_collider(file: &str, base: &str, collider: &Collider2d, report: &mut ValidationReport) {
    for (field, value) in [
        ("offset.0", collider.offset[0]),
        ("offset.1", collider.offset[1]),
    ] {
        check_finite(file, &format!("{base}.{field}"), value, report);
    }
    let (path, extents) = match &collider.shape {
        ColliderShape2d::Aabb { half_extents } => ("shape.Aabb.half_extents", *half_extents),
        ColliderShape2d::Circle { radius } => {
            let radius_path = format!("{base}.shape.Circle.radius");
            check_finite(file, &radius_path, *radius, report);
            if radius.is_finite() && *radius <= 0.0 {
                report.error(
                    file,
                    radius_path,
                    "NON_POSITIVE_RADIUS",
                    "collider radius must be greater than zero",
                );
            }
            return validate_collider_layers(file, base, collider, report);
        }
    };
    for (index, value) in extents.into_iter().enumerate() {
        let field = format!("{path}.{index}");
        check_finite(file, &format!("{base}.{field}"), value, report);
        if value.is_finite() && value <= 0.0 {
            report.error(
                file,
                format!("{base}.{field}"),
                "NON_POSITIVE_EXTENT",
                "collider half extents must be greater than zero",
            );
        }
    }
    validate_collider_layers(file, base, collider, report)
}

fn validate_collider_layers(
    file: &str,
    base: &str,
    collider: &Collider2d,
    report: &mut ValidationReport,
) {
    if collider.layer == 0 {
        report.error(
            file,
            format!("{base}.layer"),
            "EMPTY_LAYER",
            "collider layer must have at least one bit set",
        );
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
            report.warning(
                file,
                format!("{base}.{field}"),
                "ZERO_SCALE",
                "scale is zero; entity will be hidden (prefer Visible component)",
            );
        }
    }
}

fn validate_camera(file: &str, base: &str, camera: &Camera2D, report: &mut ValidationReport) {
    check_finite(file, &format!("{base}.x"), camera.x, report);
    check_finite(file, &format!("{base}.y"), camera.y, report);
    check_finite(file, &format!("{base}.zoom"), camera.zoom, report);
    if camera.zoom.is_finite()
        && !(crate::MIN_ZOOM..=crate::MAX_REASONABLE_ZOOM).contains(&camera.zoom)
    {
        report.error(
            file,
            format!("{base}.zoom"),
            "INVALID_ZOOM",
            format!(
                "camera zoom must be in {}..={}",
                crate::MIN_ZOOM,
                crate::MAX_REASONABLE_ZOOM
            ),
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

    if !(shape.shadow_feather.is_finite() && (0.0..=256.0).contains(&shape.shadow_feather)) {
        report.error(
            file,
            format!("{base}.shadow_feather"),
            "INVALID_SHADOW",
            "shadow_feather must be finite and in 0..=256",
        );
    }
    if !(shape.shadow_strength.is_finite() && (0.0..=1.0).contains(&shape.shadow_strength)) {
        report.error(
            file,
            format!("{base}.shadow_strength"),
            "INVALID_SHADOW",
            "shadow_strength must be finite and in 0..=1",
        );
    }
    for (axis, offset) in shape.shadow_offset.iter().enumerate() {
        if !(offset.is_finite() && offset.abs() <= 4096.0) {
            report.error(
                file,
                format!("{base}.shadow_offset[{axis}]"),
                "INVALID_SHADOW",
                "shadow_offset must be finite and within +/-4096",
            );
        }
    }
    if let Some(rect) = shape.clip_rect
        && (!rect.iter().all(|v| v.is_finite()) || rect[2] < 0.0 || rect[3] < 0.0)
    {
        report.error(
            file,
            format!("{base}.clip_rect"),
            "INVALID_CLIP_RECT",
            "clip_rect values must be finite with non-negative width and height",
        );
    }
}

pub(crate) fn is_safe_relative_asset(raw: &str) -> bool {
    use std::path::{Component, Path};

    if raw.is_empty() || raw.contains('\0') {
        return false;
    }
    let bytes = raw.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if raw.starts_with('/') || raw.starts_with('\\') || has_drive {
        return false;
    }
    if raw.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }
    let path = Path::new(raw);
    if path.is_absolute() || path.has_root() {
        return false;
    }
    path.components().all(|c| {
        !matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

pub(crate) fn is_safe_2d_asset(raw: &str) -> bool {
    if let Some(rest) = raw.strip_prefix("../assets/") {
        is_safe_relative_asset(rest)
    } else {
        is_safe_relative_asset(raw)
    }
}

fn validate_sprite(file: &str, base: &str, sprite: &SpriteRenderer, report: &mut ValidationReport) {
    if sprite.atlas.trim().is_empty() {
        report.error(
            file,
            format!("{base}.atlas"),
            "EMPTY_ASSET_PATH",
            "atlas path must not be empty",
        );
    } else if !is_safe_2d_asset(&sprite.atlas) {
        report.error(
            file,
            format!("{base}.atlas"),
            "UNSAFE_PATH",
            "atlas path must be a safe relative path",
        );
    }
    if sprite.frame.trim().is_empty() {
        report.error(
            file,
            format!("{base}.frame"),
            "EMPTY_FRAME",
            "frame name must not be empty",
        );
    }
    check_color(file, &format!("{base}.color"), &sprite.color, report);
    check_finite(file, &format!("{base}.z_layer"), sprite.z_layer, report);
}

fn validate_nine_slice(file: &str, base: &str, nine: &NineSlice, report: &mut ValidationReport) {
    if nine.atlas.trim().is_empty() {
        report.error(
            file,
            format!("{base}.atlas"),
            "EMPTY_ASSET_PATH",
            "atlas path must not be empty",
        );
    } else if !is_safe_2d_asset(&nine.atlas) {
        report.error(
            file,
            format!("{base}.atlas"),
            "UNSAFE_PATH",
            "atlas path must be a safe relative path",
        );
    }
    if nine.frame.trim().is_empty() {
        report.error(
            file,
            format!("{base}.frame"),
            "EMPTY_FRAME",
            "frame name must not be empty",
        );
    }
    for (index, value) in nine.border.iter().enumerate() {
        check_finite(file, &format!("{base}.border[{index}]"), *value, report);
        if value.is_finite() && *value < 0.0 {
            report.error(
                file,
                format!("{base}.border[{index}]"),
                "INVALID_BORDER",
                "border sizes must be non-negative",
            );
        }
    }
    check_color(file, &format!("{base}.color"), &nine.color, report);
    check_finite(file, &format!("{base}.z_layer"), nine.z_layer, report);
}

fn validate_text(file: &str, base: &str, text: &TextMsdf, report: &mut ValidationReport) {
    if text.font.trim().is_empty() {
        report.error(
            file,
            format!("{base}.font"),
            "EMPTY_ASSET_PATH",
            "font path must not be empty",
        );
    } else if !is_safe_2d_asset(&text.font) {
        report.error(
            file,
            format!("{base}.font"),
            "UNSAFE_PATH",
            "font path must be a safe relative path",
        );
    }
    if text.text.is_empty() && !text.dynamic {
        report.warning(
            file,
            format!("{base}.text"),
            "EMPTY_TEXT",
            "text is empty; placeholder or dynamic text should be populated at runtime",
        );
    }
    check_finite(file, &format!("{base}.size"), text.size, report);
    if text.size.is_finite() && !(text.size > 0.0 && text.size <= 4096.0) {
        report.error(
            file,
            format!("{base}.size"),
            "INVALID_TEXT_SIZE",
            "text size must be in 0..=4096",
        );
    }
    check_color(file, &format!("{base}.color"), &text.color, report);
    check_finite(file, &format!("{base}.z_layer"), text.z_layer, report);
    if let Some(max_width) = text.max_width {
        check_finite(file, &format!("{base}.max_width"), max_width, report);
        if max_width.is_finite() && max_width <= 0.0 {
            report.error(
                file,
                format!("{base}.max_width"),
                "INVALID_MAX_WIDTH",
                "max_width must be greater than 0",
            );
        }
    }
}

pub(crate) fn check_finite(file: &str, path: &str, value: f32, report: &mut ValidationReport) {
    if !value.is_finite() {
        report.error(file, path, "NON_FINITE", "value must be finite");
    }
}

pub(crate) fn check_color(file: &str, path: &str, color: &[f32; 4], report: &mut ValidationReport) {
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

    #[test]
    fn max_exact_script_id_boundary_is_enforced() {
        let max_id = crate::MAX_EXACT_SCRIPT_ID;
        let ok_json = format!(
            r#"{{
                "version": 1,
                "name": "demo",
                "canvas": {{ "width": 10, "height": 10 }},
                "root_entities": [ {{ "id": {max_id} }} ]
            }}"#
        );
        assert!(validate_scene("scene.json", &ok_json).is_ok());

        let too_large = max_id + 1;
        let err_json = format!(
            r#"{{
                "version": 1,
                "name": "demo",
                "canvas": {{ "width": 10, "height": 10 }},
                "root_entities": [ {{ "id": {too_large} }} ]
            }}"#
        );
        let report = validate_scene("scene.json", &err_json).unwrap_err();
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "ID_TOO_LARGE"),
            "expected ID_TOO_LARGE, got: {:?}",
            report.errors
        );
    }

    #[test]
    fn u64_max_id_is_reserved() {
        let json = format!(
            r#"{{
                "version": 1,
                "name": "demo",
                "canvas": {{ "width": 10, "height": 10 }},
                "root_entities": [ {{ "id": {} }} ]
            }}"#,
            u64::MAX
        );
        let report = validate_scene("scene.json", &json).unwrap_err();
        assert!(
            report.errors.iter().any(|error| {
                error.code == "ID_RESERVED" && error.path.ends_with("root_entities[0].id")
            }),
            "{:?}",
            report.errors
        );
    }

    #[test]
    fn shadow_fields_are_range_checked() {
        for shape in [
            r#"{ "shape": "circle", "size": [100.0, 100.0], "shadow_feather": 300.0 }"#,
            r#"{ "shape": "circle", "size": [100.0, 100.0], "shadow_strength": 2.0 }"#,
            r#"{ "shape": "circle", "size": [100.0, 100.0], "shadow_offset": [5000.0, 0.0] }"#,
        ] {
            let report = validate_scene("scene.json", &base_scene(shape)).unwrap_err();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.code == "INVALID_SHADOW"),
                "{shape}: {:?}",
                report.errors
            );
        }
        let ok = base_scene(
            r#"{ "shape": "circle", "size": [100.0, 100.0], "shadow_feather": 12.0, "shadow_strength": 0.5, "shadow_offset": [4.0, -4.0] }"#,
        );
        assert!(validate_scene("scene.json", &ok).is_ok());
    }

    #[test]
    fn clip_rect_must_be_finite_and_non_negative() {
        let valid = base_scene(
            r#"{ "shape": "rounded_rect", "size": [100.0, 100.0], "clip_rect": [10.0, 20.0, 30.0, 40.0] }"#,
        );
        assert!(validate_scene("scene.json", &valid).is_ok());

        for rect in ["[10.0, 20.0, -1.0, 40.0]", "[10.0, 20.0, 30.0, -1.0]"] {
            let json = base_scene(&format!(
                r#"{{ "shape": "rounded_rect", "size": [100.0, 100.0], "clip_rect": {rect} }}"#
            ));
            let report = validate_scene("scene.json", &json).unwrap_err();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.code == "INVALID_CLIP_RECT"
                        && error.path.ends_with("ShapeSdf.clip_rect")),
                "{rect}: {:?}",
                report.errors
            );
        }

        let mut scene: Scene = serde_json::from_str(&valid).unwrap();
        scene.root_entities[0]
            .components
            .shape_sdf
            .as_mut()
            .unwrap()
            .clip_rect = Some([f32::NAN, 0.0, 10.0, 10.0]);
        let mut report = ValidationReport::default();
        validate_scene_semantics("scene.json", &scene, &mut report);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "INVALID_CLIP_RECT"
                    && error.path.ends_with("ShapeSdf.clip_rect")),
            "{:?}",
            report.errors
        );
    }

    #[test]
    fn collider_errors_name_the_enum_shape_path() {
        let circle = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 10, "height": 10 },
            "root_entities": [ {
                "components": {
                    "Collider2d": { "shape": { "Circle": { "radius": 0.0 } } }
                }
            } ]
        }"#;
        let report = validate_scene("scene.json", circle).unwrap_err();
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "NON_POSITIVE_RADIUS"
                    && error.path
                        == "$.root_entities[0].components.Collider2d.shape.Circle.radius"),
            "{:?}",
            report.errors
        );

        let aabb = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 10, "height": 10 },
            "root_entities": [ {
                "components": {
                    "Collider2d": { "shape": { "Aabb": { "half_extents": [4.0, 0.0] } } }
                }
            } ]
        }"#;
        let report = validate_scene("scene.json", aabb).unwrap_err();
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "NON_POSITIVE_EXTENT"
                    && error.path
                        == "$.root_entities[0].components.Collider2d.shape.Aabb.half_extents.1"),
            "{:?}",
            report.errors
        );
    }
}

#[test]
fn validate_rejects_invalid_flipbook_fps_and_tween_values() {
    let mut scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"tests","canvas":{"width":200,"height":400},"root_entities":[]}"#,
    )
    .unwrap();
    scene.flipbooks.push(crate::FlipbookDef {
        entity: 1,
        atlas: "a".into(),
        frames: vec!["a".into()],
        fps: 3841.,
        looping: false,
        z_layer: 0.,
    });
    scene.tweens.push(crate::TweenDef {
        entity: 1,
        property: crate::TweenPropertyName::Position,
        from: [f32::NAN; 4],
        to: [f32::INFINITY; 4],
        seconds: -1.,
        easing: crate::EasingName::Linear,
    });
    let mut report = ValidationReport::default();
    validate_scene_semantics("test", &scene, &mut report);
    assert_eq!(
        report
            .errors
            .iter()
            .filter(|e| e.code == "INVALID_FPS" || e.code == "INVALID_TWEEN")
            .count(),
        4
    );
}

#[test]
fn validation_report_overflow_replaces_only_last_error() {
    let mut report = ValidationReport::default();
    for index in 0..MAX_ERRORS {
        report.error("f", index.to_string(), "BAD", "invalid");
    }
    assert!(!report.truncated());
    assert_eq!(report.errors[MAX_ERRORS - 1].path, "255");
    for _ in 0..1000 {
        report.error("f", "overflow", "BAD", "invalid");
    }
    assert!(report.truncated());
    assert_eq!(report.errors.len(), 256);
    assert_eq!(report.errors[254].path, "254");
    assert_eq!(
        report
            .errors
            .iter()
            .filter(|e| e.code == "TOO_MANY_ERRORS")
            .count(),
        1
    );
}

#[test]
fn validation_report_warning_overflow_caps_at_max_errors() {
    let mut report = ValidationReport::default();
    for index in 0..MAX_ERRORS {
        report.warning("f", index.to_string(), "ZERO_SCALE", "zero");
    }
    assert_eq!(report.warnings.len(), MAX_ERRORS);
    assert_eq!(report.warnings[MAX_ERRORS - 1].path, "255");
    for _ in 0..100 {
        report.warning("f", "overflow", "EMPTY_TEXT", "empty");
    }
    assert_eq!(report.warnings.len(), MAX_ERRORS);
    assert_eq!(report.warnings[MAX_ERRORS - 1].code, "TOO_MANY_WARNINGS");
    assert_eq!(
        report
            .warnings
            .iter()
            .filter(|e| e.code == "TOO_MANY_WARNINGS")
            .count(),
        1
    );
}

#[test]
fn validate_scene_with_warnings_surfaces_zero_scale_and_empty_text() {
    let json = r#"{
        "version": 1,
        "name": "warn_demo",
        "canvas": { "width": 100, "height": 100 },
        "root_entities": [{
            "id": 1,
            "components": {
                "Transform": { "x": 10.0, "y": 10.0, "scale_x": 0.0 },
                "TextMsdf": { "font": "assets/font.msdf.json", "text": "" }
            }
        }]
    }"#;
    let (_scene, warnings) = validate_scene_with_warnings("warn.json", json).expect("valid scene");
    assert!(warnings.iter().any(|w| w.code == "ZERO_SCALE"));
    assert!(warnings.iter().any(|w| w.code == "EMPTY_TEXT"));
}

#[test]
fn dynamic_empty_text_suppresses_empty_text_warning_and_shape_default_is_sane() {
    let shape = ShapeSdf::default();
    assert_eq!(shape.shape, ShapeKind::RoundedRect);
    assert_eq!(shape.size, [32.0, 32.0]);
    assert_eq!(shape.fill, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(shape.border_width, 0.0);
    assert_eq!(shape.clip_rect, None);

    let json = r#"{
        "version": 1,
        "name": "dyn_text",
        "canvas": { "width": 320, "height": 240 },
        "root_entities": [
            {
                "id": 1,
                "components": {
                    "Transform": { "x": 10, "y": 10 },
                    "TextMsdf": { "font": "fonts/main.msdf.json", "text": "", "dynamic": true }
                }
            }
        ]
    }"#;
    let (_scene, warnings) = validate_scene_with_warnings("dyn.scene.json", json).unwrap();
    assert!(
        !warnings.iter().any(|w| w.code == "EMPTY_TEXT"),
        "expected dynamic=true to suppress EMPTY_TEXT: {warnings:?}"
    );
}

#[test]
fn too_many_entities_still_runs_structural_checks() {
    let mut scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"big","canvas":{"width":10,"height":10},"root_entities":[]}"#,
    )
    .unwrap();
    scene.instances.push(crate::InstanceTable {
        prefab: "missing_prefab".into(),
        fields: Vec::new(),
        rows: vec![Vec::new(); 100_001],
    });
    scene.tweens.push(crate::TweenDef {
        entity: 99,
        property: crate::TweenPropertyName::Position,
        from: [0.0; 4],
        to: [1.0; 4],
        seconds: -1.0,
        easing: crate::EasingName::Linear,
    });
    let mut report = ValidationReport::default();
    validate_scene_semantics("big.json", &scene, &mut report);
    assert!(report.errors.iter().any(|e| e.code == "TOO_MANY_ENTITIES"));
    assert!(report.errors.iter().any(|e| e.code == "UNKNOWN_PREFAB"));
    assert!(report.errors.iter().any(|e| e.code == "INVALID_TWEEN"));
}

#[test]
fn unsafe_2d_asset_paths_rejected_while_sibling_assets_allowed() {
    assert!(is_safe_2d_asset("../assets/textures/ui.atlas.json"));
    for bad in [
        "../escape.atlas.json",
        "../../escape.wgsl",
        "../assets/../../escape.json",
        "/abs/path.atlas.json",
        "C:\\drive\\a.atlas.json",
        "\\\\unc\\share\\a.atlas.json",
        "..\\assets\\foo.atlas.json",
        "a\0b.atlas.json",
    ] {
        assert!(!is_safe_2d_asset(bad), "expected unsafe: {bad}");
    }
    let bad_scene = r#"{
        "version": 1,
        "name": "unsafe_assets",
        "canvas": { "width": 100, "height": 100 },
        "root_entities": [
            { "id": 1, "components": { "SpriteRenderer": { "atlas": "../escape.atlas.json", "frame": "a" } } },
            { "id": 2, "components": { "NineSlice": { "atlas": "/abs/ui.atlas.json", "frame": "a", "border": [1,1,1,1] } } },
            { "id": 3, "components": { "TextMsdf": { "font": "C:\\fonts\\f.msdf.json", "text": "x" } } },
            { "id": 4, "components": { "Tilemap": { "atlas": "\\\\unc\\s\\t.atlas.json", "tile_size": [8,8], "rows": ["."], "legend": {} } } },
            { "id": 5, "components": { "Material2d": { "shader": "../../escape.wgsl" } } }
        ]
    }"#;
    let report = validate_scene("unsafe.json", bad_scene).unwrap_err();
    let unsafe_count = report
        .errors
        .iter()
        .filter(|e| e.code == "UNSAFE_PATH")
        .count();
    assert_eq!(unsafe_count, 5, "{:?}", report.errors);
}

#[test]
fn ellipse_allows_non_uniform_size_while_circle_requires_square() {
    let ellipse_scene = r#"{
        "version": 1,
        "name": "ellipse_ok",
        "canvas": { "width": 320, "height": 240 },
        "root_entities": [
            { "id": 1, "components": { "ShapeSdf": { "shape": "ellipse", "size": [200, 60] } } }
        ]
    }"#;
    assert!(validate_scene("ellipse.json", ellipse_scene).is_ok());

    let circle_scene = r#"{
        "version": 1,
        "name": "circle_bad",
        "canvas": { "width": 320, "height": 240 },
        "root_entities": [
            { "id": 1, "components": { "ShapeSdf": { "shape": "circle", "size": [200, 60] } } }
        ]
    }"#;
    let err = validate_scene("circle.json", circle_scene).unwrap_err();
    assert!(err.errors.iter().any(|e| e.code == "CIRCLE_NOT_SQUARE"));
}
