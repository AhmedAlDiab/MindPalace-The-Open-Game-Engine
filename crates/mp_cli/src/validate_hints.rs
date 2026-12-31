//! Self-explaining validation hints, generated in `mp_cli` so
//! `mp_schema::validate` stays modular (guardrail: hints live here, not in
//! the schema crate).
//!
//! `enrich` fills `ValidationError.hint` for the common agent-fixable
//! classes — unknown fields (with the valid field list for that context),
//! invalid enum values (with the allowed values), missing fields and
//! semantic range errors — so `--json` consumers fix scenes in one turn
//! without reading the generated schema.

use mp_schema::ValidationReport;

/// Per-list limit for errors and warnings in `validate --json` output.
pub const MAX_JSON_ERRORS: usize = 50;

/// Alphabetically sorted catalog of stable machine-readable error codes.
pub const ERROR_CODES: &[&str] = &[
    "ATLAS_FRAME_OUT_OF_BOUNDS",
    "CIRCLE_NOT_SQUARE",
    "CORRUPT_UNDO_SNAPSHOT",
    "DUPLICATE_CAMERA",
    "DUPLICATE_ID",
    "DUPLICATE_INSTANCE_FIELD",
    "DUPLICATE_INSTANCE_ROW",
    "EMPTY_ASSET_PATH",
    "EMPTY_ATLAS_FRAME",
    "EMPTY_FRAME",
    "EMPTY_FRAMES",
    "EMPTY_NAME",
    "EMPTY_TEXT",
    "INSTANCE_ARITY",
    "INVALID_BORDER",
    "INVALID_BORDER_WIDTH",
    "INVALID_CANVAS",
    "INVALID_COLOR",
    "INVALID_CORNER_RADIUS",
    "INVALID_EMITTER",
    "INVALID_FONT_META",
    "INVALID_FPS",
    "INVALID_INSTANCE_VALUE",
    "INVALID_JSON",
    "INVALID_MAX_WIDTH",
    "INVALID_PATCH_POINTER",
    "INVALID_SHADER",
    "INVALID_SHADER_PATH",
    "INVALID_SIZE",
    "INVALID_TEXT_SIZE",
    "INVALID_TILEMAP",
    "INVALID_TILE_KEY",
    "INVALID_TILE_SIZE",
    "INVALID_TRANSITION",
    "INVALID_TWEEN",
    "INVALID_TYPE",
    "INVALID_UI_RANGE",
    "INVALID_UI_SIZE",
    "INVALID_VALUE",
    "INVALID_ZOOM",
    "LABEL_TOO_LONG",
    "MISSING_ASSET",
    "MISSING_ATLAS_FRAME",
    "MISSING_ENTITY",
    "MISSING_FIELD",
    "MISSING_REQUIRED_ENTITY",
    "MISSING_TILEMAP_ATLAS",
    "NON_FINITE",
    "NO_UNDO_SNAPSHOT",
    "PARENT_CYCLE",
    "PARENT_DEPTH",
    "PARENT_MISSING",
    "PARENT_SELF",
    "REV_MISMATCH",
    "SHADER_GPU_CHECK_SKIPPED",
    "SHADER_TOO_LARGE",
    "TOO_MANY_ENTITIES",
    "TOO_MANY_ERRORS",
    "TOO_MANY_NAMED_NODES",
    "TOO_MANY_TEXTS",
    "TOO_MANY_UI_NODES",
    "TOO_MANY_WARNINGS",
    "TOO_MANY_WIDGETS",
    "UNKNOWN_ACTION",
    "UNKNOWN_COMPONENT",
    "UNKNOWN_FIELD",
    "UNKNOWN_INSTANCE_FIELD",
    "UNKNOWN_PREFAB",
    "UNKNOWN_TILE_CHAR",
    "UNREADABLE_ASSET",
    "UNSAFE_PATH",
    "UNSUPPORTED_VERSION",
    "ZERO_SCALE",
];

/// Fill hints on every error/warning in `report`.
pub fn enrich(report: &mut ValidationReport) {
    for error in report.errors.iter_mut().chain(report.warnings.iter_mut()) {
        if error.hint.is_empty() {
            error.hint = hint_for(&error.path, &error.code, &error.message);
        }
    }
}

/// Suggest scene-relative `../assets/<suffix>` when a `MISSING_ASSET` under
/// `scenes/` actually exists beneath `<project>/assets/`.
pub fn enrich_missing_assets(report: &mut ValidationReport, scene_path: &std::path::Path) {
    let project_root = mp_platform::assets::project_root(scene_path);
    let Some(scene_dir) = scene_path.parent() else {
        return;
    };
    let assets_dir = project_root.join("assets");
    for error in &mut report.errors {
        if error.code != "MISSING_ASSET" || !error.hint.is_empty() {
            continue;
        }
        let Some(rel_suffix) = extract_scene_relative_suffix(&error.message, scene_dir) else {
            continue;
        };
        if assets_dir.join(&rel_suffix).is_file() {
            error.hint =
                format!("found at assets/{rel_suffix}; use scene-relative ../assets/{rel_suffix}");
        }
    }
}

fn extract_scene_relative_suffix(message: &str, scene_dir: &std::path::Path) -> Option<String> {
    let norm_scene_dir = scene_dir.to_string_lossy().replace('\\', "/");
    let prefix = format!("{}/", norm_scene_dir.trim_end_matches('/'));
    let norm_msg = message.replace('\\', "/");
    if let Some((_, after)) = norm_msg.split_once(&prefix) {
        let candidate = after.split(':').next()?.trim();
        if !candidate.is_empty()
            && !candidate.starts_with("assets/")
            && !candidate.starts_with("../")
        {
            return Some(candidate.to_owned());
        }
    }
    if let Some((_, after)) = norm_msg.split_once("referenced 3D asset not found:") {
        let candidate = after.trim();
        if !candidate.is_empty()
            && !candidate.starts_with("assets/")
            && !candidate.starts_with("../")
        {
            return Some(candidate.to_owned());
        }
    }
    None
}

/// Cap both diagnostic lists and report whether either lost entries.
pub fn cap_for_json(report: &mut ValidationReport) -> bool {
    let truncated =
        report.errors.len() > MAX_JSON_ERRORS || report.warnings.len() > MAX_JSON_ERRORS;
    report.errors.truncate(MAX_JSON_ERRORS);
    report.warnings.truncate(MAX_JSON_ERRORS);
    truncated
}

fn hint_for(path: &str, code: &str, message: &str) -> String {
    // "unknown variant" enum failures classify as SCHEMA upstream; route
    // them to the enum hint regardless of code.
    if message.contains("unknown variant") {
        return enum_hint(path, message);
    }
    match code {
        "UNKNOWN_FIELD" => unknown_field_hint(path, message),
        "MISSING_FIELD" => missing_field_hint(message),
        "INVALID_VALUE" => enum_hint(path, message),
        "INVALID_TYPE" => type_hint(message),
        "INVALID_SIZE" | "INVALID_CANVAS" => "expected a finite number in 0..=16384".to_owned(),
        "INVALID_COLOR" => "each channel must be finite and in 0..=1".to_owned(),
        "INVALID_CORNER_RADIUS" | "INVALID_BORDER_WIDTH" => {
            "must be within 0..=min(width, height) / 2".to_owned()
        }
        "DUPLICATE_ID" => "entity ids must be unique; remove or renumber the duplicate".to_owned(),
        "PARENT_SELF" | "PARENT_CYCLE" => {
            "remove the parent cycle; Parent.entity must identify an ancestor".to_owned()
        }
        "PARENT_MISSING" => {
            "set Parent.entity to an existing explicit or automatically assigned entity id"
                .to_owned()
        }
        "PARENT_DEPTH" => "flatten the parent hierarchy to at most 16 links".to_owned(),
        "MISSING_ENTITY" => {
            "reference an existing explicit or automatically assigned entity id".to_owned()
        }
        "EMPTY_FRAMES" => "add at least one atlas frame name to the flipbook".to_owned(),
        "INVALID_FPS" => "set flipbook fps to a finite value in (0, 3840]".to_owned(),
        "INVALID_TWEEN" => "use finite from/to values and a non-negative duration".to_owned(),
        "INVALID_EMITTER" => {
            "use positive lifetime, non-negative sizes/rate, and ordered speed [min, max]"
                .to_owned()
        }
        "INVALID_TRANSITION" => {
            "use finite non-negative durations with at least one greater than zero".to_owned()
        }
        "DUPLICATE_CAMERA" => {
            "keep exactly one Camera2D, or omit cameras for the centered default".to_owned()
        }
        "EMPTY_NAME" => "give the scene/entity a non-empty name".to_owned(),
        "EMPTY_TEXT" => "empty text renders nothing; populate at runtime".to_owned(),
        "EMPTY_ASSET_PATH" => "point this at a baked asset (see `mp bake`)".to_owned(),
        "ZERO_SCALE" => "entity is hidden at zero scale; prefer `Visible: false`".to_owned(),
        "INVALID_ZOOM" => "zoom must be positive (1.0 = canvas-native)".to_owned(),
        "INVALID_TEXT_SIZE" | "INVALID_UI_SIZE" => {
            "size must be finite and in (0, 4096]".to_owned()
        }
        "INVALID_UI_RANGE" => "value must be finite and within valid UI bounds".to_owned(),
        "INVALID_MAX_WIDTH" => "max_width must be positive, or omit it".to_owned(),
        "CIRCLE_NOT_SQUARE" => "circle shapes need equal width and height".to_owned(),
        "TOO_MANY_ENTITIES" => "split the scene; hard limit is 100000 entities".to_owned(),
        "UNSUPPORTED_VERSION" => "regenerate the scene with `mp new` (format v1)".to_owned(),
        "NON_FINITE" => "replace NaN/Infinity with a finite number".to_owned(),
        "INVALID_BORDER" => "border sizes must be non-negative".to_owned(),
        "EMPTY_FRAME" => "name an existing frame in the atlas meta".to_owned(),
        "MISSING_ATLAS_FRAME" => {
            "check that the frame exists in the referenced atlas meta".to_owned()
        }
        "EMPTY_ATLAS_FRAME" => "give the atlas frame non-zero width and height".to_owned(),
        "ATLAS_FRAME_OUT_OF_BOUNDS" => "keep atlas frame rect inside atlas image bounds".to_owned(),
        "INVALID_FONT_META" => "font meta line_height must be finite and positive".to_owned(),
        "INVALID_JSON" => "fix the JSON syntax at the reported position".to_owned(),
        "UNKNOWN_PREFAB" => {
            "define the referenced prefab key under `prefabs` or fix the instance's `prefab` name"
                .to_owned()
        }
        "UNKNOWN_INSTANCE_FIELD" => {
            "remove the unknown field name from the instance group's `fields` list or match a valid component field"
                .to_owned()
        }
        "DUPLICATE_INSTANCE_FIELD" => {
            "list each field name only once in the instance group's `fields` array".to_owned()
        }
        "INSTANCE_ARITY" => {
            "match each row's length in `rows` to the length of `fields`".to_owned()
        }
        "DUPLICATE_INSTANCE_ROW" => {
            "assign a unique entity id to every row in `instances`".to_owned()
        }
        "INVALID_INSTANCE_VALUE" => {
            "match the row value's JSON type and range to the target prefab field".to_owned()
        }
        "INVALID_TILE_SIZE" => "tile_size components must be finite and in (0, 16384]".to_owned(),
        "INVALID_TILEMAP" => {
            "keep rows non-empty, printable ASCII, <= 512 per axis, and <= 65536 cells".to_owned()
        }
        "INVALID_TILE_KEY" => {
            "use single printable ASCII characters as Tilemap.legend keys".to_owned()
        }
        "MISSING_TILEMAP_ATLAS" => {
            "set Tilemap.atlas to a baked .atlas.json when legend entries use frame".to_owned()
        }
        "UNKNOWN_TILE_CHAR" => {
            "define every row character in Tilemap.legend (or use ' ' / '.' for air)".to_owned()
        }
        "INVALID_SHADER_PATH" => {
            "set Material2d.shader to a relative .wgsl path inside the project root".to_owned()
        }
        "SHADER_TOO_LARGE" => "keep custom Material2d shaders under 256 KiB".to_owned(),
        "INVALID_SHADER" => {
            "define `fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32>` with valid WGSL"
                .to_owned()
        }
        "TOO_MANY_WIDGETS" => {
            format!(
                "keep stateful UI widgets at or below {} per scene (split into separate screens)",
                mp_schema::MAX_UI_WIDGETS
            )
        }
        "TOO_MANY_TEXTS" => {
            format!(
                "keep UI text nodes at or below {} per scene",
                mp_schema::MAX_UI_TEXTS
            )
        }
        "TOO_MANY_UI_NODES" => {
            format!(
                "keep total UI nodes at or below {} per scene (split into separate screens)",
                mp_schema::MAX_UI_NODES
            )
        }
        "TOO_MANY_NAMED_NODES" => {
            format!(
                "keep named UI nodes at or below {} per scene (drop unused name fields)",
                mp_schema::MAX_UI_NAMED_NODES
            )
        }
        "LABEL_TOO_LONG" => {
            "shorten UI label/text to at most 96 UTF-8 bytes".to_owned()
        }
        "TOO_MANY_WARNINGS" => "fix earlier warnings to see remaining diagnostics".to_owned(),
        "UNSAFE_PATH" => {
            "use a relative asset path inside the project root (no absolute, drive, UNC, or escaping `..` segments)"
                .to_owned()
        }
        _ => String::new(),
    }
}

fn unknown_field_hint(path: &str, message: &str) -> String {
    let field = message
        .split('`')
        .nth(1)
        .map(str::to_owned)
        .unwrap_or_else(|| "field".to_owned());
    let valid = valid_fields_for(path);
    if valid.is_empty() {
        format!("remove unknown field `{field}`")
    } else {
        let suggestion = crate::suggest::format_suggestion_prefix(&field, &valid);
        format!(
            "{suggestion}remove unknown field `{field}`; valid here: {}",
            valid.join(", ")
        )
    }
}

fn missing_field_hint(message: &str) -> String {
    match message.split('`').nth(1) {
        Some(field) => format!("add the required field `{field}`"),
        None => "add the missing required field".to_owned(),
    }
}

fn enum_hint(path: &str, message: &str) -> String {
    // serde phrasings: "expected one of `a`, `b`" / "expected `a` or `b`".
    let variants: Vec<String> = message
        .split("expected ")
        .nth(1)
        .map(|rest| {
            let rest = rest.strip_prefix("one of ").unwrap_or(rest);
            let rest = rest.split(" at line").next().unwrap_or(rest);
            rest.replace(" or ", ", ")
                .split(", ")
                .map(|v| v.trim().trim_matches('`').to_owned())
                .filter(|v| !v.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let variants: Vec<&str> = variants.iter().map(String::as_str).collect();
    if !variants.is_empty() {
        let bad = message
            .split("unknown variant `")
            .nth(1)
            .and_then(|s| s.split('`').next())
            .unwrap_or("");
        let suggestion = if bad.is_empty() {
            String::new()
        } else if (path.contains("WidgetDef") || path.contains(".ui.") || path.contains(".type"))
            && let Some(alias) = match bad {
                "grid" => Some("grid_layout"),
                "label" => Some("text"),
                _ => None,
            }
        {
            format!("did you mean `{alias}`? ")
        } else {
            crate::suggest::format_suggestion_prefix(bad, &variants)
        };
        return format!("{suggestion}expected one of: {}", variants.join(", "));
    }
    let fallback: &[&str] = if path.ends_with(".shape") {
        &["rounded_rect", "circle"]
    } else if path.ends_with(".align") {
        &["left", "center", "right"]
    } else if path.contains("WidgetDef") || path.contains(".type") {
        &[
            "stack",
            "text",
            "button",
            "toggle",
            "slider",
            "scroll",
            "image",
            "modal",
            "progress_bar",
            "gauge",
            "badge",
            "grid_layout",
            "radial_dial",
        ]
    } else {
        &[]
    };
    if fallback.is_empty() {
        String::new()
    } else {
        format!("expected one of: {}", fallback.join(", "))
    }
}

fn type_hint(message: &str) -> String {
    // e.g. "invalid type: string \"x\", expected struct Canvas"
    match message.split("expected ").nth(1) {
        Some(expected) => format!("expected {}", expected.trim().trim_matches('"')),
        None => "value has the wrong JSON type".to_owned(),
    }
}

/// Valid field names by path context (matches the serde structs).
fn valid_fields_for(path: &str) -> Vec<&'static str> {
    let p = path.to_lowercase();
    if p.contains("components.transform") {
        vec!["x", "y", "rot", "scale_x", "scale_y"]
    } else if p.contains("components.parent") {
        vec!["entity"]
    } else if p.contains("components.camera2d") {
        vec!["x", "y", "zoom"]
    } else if p.contains("components.shapesdf") {
        vec![
            "shape",
            "size",
            "corner_radius",
            "fill",
            "border",
            "border_width",
            "shadow_feather",
            "shadow_offset",
            "shadow_strength",
            "z_layer",
            "clip_rect",
        ]
    } else if p.contains("components.screenspace") {
        vec![]
    } else if p.contains("components.spriterenderer") {
        vec!["atlas", "frame", "color", "z_layer"]
    } else if p.contains("components.spriteoptions") {
        vec!["additive", "depth_hint"]
    } else if p.contains("components.mesh3d") {
        vec!["mesh", "material", "cast_shadows", "depth_override"]
    } else if p.contains("components.camera3d") {
        vec![
            "position",
            "target",
            "up",
            "fov_deg",
            "ortho_size",
            "near",
            "far",
        ]
    } else if p.contains("components.custom") {
        vec![]
    } else if p.contains("components.nineslice") {
        vec!["atlas", "frame", "border", "color", "z_layer"]
    } else if p.contains("components.textmsdf") {
        vec![
            "font",
            "text",
            "size",
            "color",
            "z_layer",
            "max_width",
            "align",
        ]
    } else if p.contains("components.collider2d") {
        vec!["shape", "offset", "layer", "mask", "is_trigger"]
    } else if p.contains("components.tilemap") {
        vec!["atlas", "tile_size", "z_layer", "legend", "rows"]
    } else if p.contains("components.material2d") {
        vec!["shader", "params"]
    } else if p.contains("components") {
        vec![
            "Collider2d",
            "Material2d",
            "Parent",
            "ScreenSpace",
            "Tilemap",
            "Transform",
            "Camera2D",
            "ShapeSdf",
            "SpriteRenderer",
            "NineSlice",
            "TextMsdf",
            "Visible",
        ]
    } else if p.contains("canvas") {
        vec!["width", "height", "background"]
    } else if p.contains("root_entities") {
        vec!["id", "name", "components"]
    } else if p.contains(".tweens") {
        vec!["entity", "property", "from", "to", "seconds", "easing"]
    } else if p.contains(".transitions") {
        vec!["kind", "out_seconds", "in_seconds"]
    } else if p.contains(".particle_emitters") {
        vec![
            "entity",
            "lifetime",
            "speed",
            "gravity",
            "start_size",
            "end_size",
            "start_color",
            "end_color",
            "rate",
            "burst",
        ]
    } else if p.contains(".ui.theme") {
        vec![
            "bg",
            "surface",
            "surface_pressed",
            "surface_disabled",
            "text",
            "text_disabled",
            "accent",
            "border",
            "scrim",
            "corner_radius",
            "border_width",
            "spacing",
            "shadow_feather",
            "font_size",
            "font_scale",
        ]
    } else if p.contains(".flipbooks") {
        vec!["entity", "atlas", "frames", "fps", "looping", "z_layer"]
    } else if p == "$" || p.is_empty() {
        vec![
            "version",
            "name",
            "demo_motion",
            "canvas",
            "root_entities",
            "ui",
            "tweens",
            "transitions",
            "particle_emitters",
            "flipbooks",
            "prefabs",
            "instances",
        ]
    } else {
        Vec::new()
    }
}

/// Append a `NO_UI_FONT` warning when a scene uses UI text/button labels or
/// `TextMsdf` entities but no `.msdf.json` font resolves anywhere in the scene
/// or project `assets/fonts/` directory.
pub(crate) fn append_ui_font_warning(
    file: &str,
    scene: &mp_schema::Scene,
    scene_path: &std::path::Path,
    report: &mut ValidationReport,
) {
    let has_text_msdf = scene
        .root_entities
        .iter()
        .any(|e| e.components.text_msdf.is_some());
    let has_ui_text = scene
        .ui
        .as_ref()
        .is_some_and(|ui| widget_has_text(&ui.root));
    if !has_text_msdf && !has_ui_text {
        return;
    }
    let root = mp_platform::assets::project_root(scene_path);
    let scene_dir = scene_path.parent().unwrap_or(&root);
    let font_exists = |reference: &str| {
        mp_platform::assets::resolve_within(&root, scene_dir, reference)
            .map(|rel| root.join(rel).is_file())
            .unwrap_or(false)
    };
    let theme_font_ok = scene
        .ui
        .as_ref()
        .and_then(|ui| ui.theme.as_ref())
        .and_then(|theme| theme.font.as_deref())
        .filter(|name| !name.is_empty())
        .is_some_and(font_exists);
    let explicit_font_ok = theme_font_ok
        || scene
            .root_entities
            .iter()
            .filter_map(|e| e.components.text_msdf.as_ref())
            .any(|t| font_exists(&t.font));
    let dir_has_msdf = [root.join("assets/fonts"), scene_dir.join("fonts")]
        .into_iter()
        .any(|dir| {
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries.flatten().any(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with(".msdf.json")
                })
            })
        });
    if !explicit_font_ok && !dir_has_msdf {
        report.warnings.push(mp_schema::ValidationError {
            code: "NO_UI_FONT".to_owned(),
            file: file.to_owned(),
            path: "$.ui".to_owned(),
            message: "no MSDF font resolved for UI/TextMsdf; text will render blank — add assets/fonts/*.msdf.json or run mp bake font".to_owned(),
            hint: "add assets/fonts/*.msdf.json or run `mp bake font`".to_owned(),
        });
    }
}

fn widget_has_text(widget: &mp_schema::WidgetDef) -> bool {
    match widget {
        mp_schema::WidgetDef::Text(t) => !t.text.trim().is_empty(),
        mp_schema::WidgetDef::Button(b) => !b.label.trim().is_empty(),
        mp_schema::WidgetDef::Toggle(t) => !t.label.trim().is_empty(),
        mp_schema::WidgetDef::Stack(s) => s.children.iter().any(widget_has_text),
        mp_schema::WidgetDef::Scroll(s) => s.children.iter().any(widget_has_text),
        mp_schema::WidgetDef::Modal(m) => m.children.iter().any(widget_has_text),
        mp_schema::WidgetDef::GridLayout(g) => g.children.iter().any(widget_has_text),
        mp_schema::WidgetDef::Badge(b) => !b.label.trim().is_empty(),
        mp_schema::WidgetDef::Image(_)
        | mp_schema::WidgetDef::Slider(_)
        | mp_schema::WidgetDef::ProgressBar(_)
        | mp_schema::WidgetDef::Gauge(_)
        | mp_schema::WidgetDef::RadialDial(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::ValidationError;

    fn err(path: &str, code: &str, message: &str) -> ValidationError {
        ValidationError {
            file: "scene.json".into(),
            path: path.into(),
            code: code.into(),
            message: message.into(),
            hint: String::new(),
        }
    }

    #[test]
    fn hints_cover_unknown_enum_and_missing() {
        let mut report = mp_schema::ValidationReport::default();
        report.errors.push(err(
            "$.root_entities[0].components.ShapeSdf",
            "UNKNOWN_FIELD",
            "unknown field `typo`, expected one of `shape`",
        ));
        report.errors.push(err(
            "$.root_entities[0].components.ShapeSdf.shape",
            "INVALID_VALUE",
            "unknown variant `triangle`, expected one of `rounded_rect`, `circle`",
        ));
        report
            .errors
            .push(err("$.canvas", "MISSING_FIELD", "missing field `width`"));
        enrich(&mut report);
        assert!(
            report.errors[0].hint.contains("valid here"),
            "{}",
            report.errors[0].hint
        );
        assert!(report.errors[0].hint.contains("border_width"));
        assert!(report.errors[0].hint.contains("z_layer"));
        assert!(report.errors[0].hint.contains("clip_rect"));
        assert!(
            report.errors[0].hint.chars().count() > 120,
            "expected untruncated hint: {}",
            report.errors[0].hint
        );
        assert_eq!(
            report.errors[1].hint,
            "expected one of: rounded_rect, circle"
        );
        assert_eq!(report.errors[2].hint, "add the required field `width`");
    }

    #[test]
    fn hints_cover_prefab_codes_without_truncation() {
        let mut report = mp_schema::ValidationReport::default();
        for code in [
            "UNKNOWN_PREFAB",
            "UNKNOWN_INSTANCE_FIELD",
            "DUPLICATE_INSTANCE_FIELD",
            "INSTANCE_ARITY",
            "DUPLICATE_INSTANCE_ROW",
            "INVALID_INSTANCE_VALUE",
        ] {
            report.errors.push(err("$.instances[0]", code, "invalid"));
        }
        enrich(&mut report);
        for error in &report.errors {
            assert!(!error.hint.is_empty(), "missing hint for {}", error.code);
        }
    }

    #[test]
    fn hints_cover_effect_validation_codes() {
        let mut report = mp_schema::ValidationReport::default();
        for code in [
            "MISSING_ENTITY",
            "EMPTY_FRAMES",
            "INVALID_FPS",
            "INVALID_TWEEN",
            "INVALID_EMITTER",
            "INVALID_TRANSITION",
        ] {
            report.errors.push(err("$.effects", code, "invalid"));
        }
        enrich(&mut report);
        for error in &report.errors {
            assert!(!error.hint.is_empty(), "missing hint for {}", error.code);
            assert!(
                error.hint.chars().count() <= 120,
                "hint too long for {}: {}",
                error.code,
                error.hint
            );
        }
    }

    #[test]
    fn cap_truncates_to_fifty() {
        let mut report = mp_schema::ValidationReport::default();
        for _ in 0..80 {
            report
                .errors
                .push(err("$", "UNKNOWN_FIELD", "unknown field `x`"));
        }
        assert!(cap_for_json(&mut report));
        assert_eq!(report.errors.len(), 50);
    }

    #[test]
    fn warning_overflow_marks_truncation_with_or_without_errors() {
        for errors in [0, MAX_JSON_ERRORS + 3] {
            let mut report = ValidationReport {
                errors: (0..errors)
                    .map(|_| err("$", "INVALID_SIZE", "size"))
                    .collect(),
                warnings: (0..=MAX_JSON_ERRORS)
                    .map(|i| err("$", "SHADER_GPU_CHECK_SKIPPED", &i.to_string()))
                    .collect(),
            };
            assert!(cap_for_json(&mut report));
            assert_eq!(report.errors.len(), errors.min(MAX_JSON_ERRORS));
            assert_eq!(report.warnings.len(), MAX_JSON_ERRORS);
            assert_eq!(report.warnings[0].message, "0");
            assert!(!cap_for_json(&mut report));
        }
    }

    #[test]
    fn widget_type_alias_hints_suggest_grid_layout_and_text() {
        let mut report = ValidationReport::default();
        report.errors.push(err(
            "$.ui.root.type",
            "INVALID_VALUE",
            "unknown variant `grid`, expected one of `stack`, `text`, `grid_layout`",
        ));
        report.errors.push(err(
            "$.ui.root.children[0].type",
            "INVALID_VALUE",
            "unknown variant `label`, expected one of `stack`, `text`, `button`",
        ));
        enrich(&mut report);
        assert!(
            report.errors[0]
                .hint
                .contains("did you mean `grid_layout`?")
        );
        assert!(report.errors[1].hint.contains("did you mean `text`?"));
    }

    #[test]
    fn missing_asset_hint_suggests_scene_relative_assets_prefix() {
        let dir = std::env::temp_dir().join(format!("mp-missing-hint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("assets/fonts")).unwrap();
        std::fs::write(dir.join("mindpalace.toml"), "[project]\nname=\"h\"\n").unwrap();
        std::fs::write(dir.join("assets/fonts/circuit.msdf.json"), "{}").unwrap();
        let scene_path = dir.join("scenes/main.scene.json");
        std::fs::write(&scene_path, "{}").unwrap();
        let wrong = dir.join("scenes/fonts/circuit.msdf.json");
        let mut report = ValidationReport::default();
        report.errors.push(err(
            "$.root_entities[0].components.TextMsdf.font",
            "MISSING_ASSET",
            &format!("could not read {}: No such file", wrong.display()),
        ));
        enrich_missing_assets(&mut report, &scene_path);
        assert_eq!(
            report.errors[0].hint,
            "found at assets/fonts/circuit.msdf.json; use scene-relative ../assets/fonts/circuit.msdf.json"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_ui_font_warning_fires_when_missing_and_clears_when_font_present() {
        let dir = std::env::temp_dir().join(format!("mp-no-ui-font-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(dir.join("mindpalace.toml"), "[project]\nname=\"h\"\n").unwrap();
        let scene_path = dir.join("scenes/main.scene.json");
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"ui","canvas":{"width":320,"height":240},"root_entities":[],"ui":{"root":{"type":"stack","children":[{"type":"text","text":"Hello"}]}}}"#,
        )
        .unwrap();
        std::fs::write(&scene_path, "{}").unwrap();
        let mut report = ValidationReport::default();
        append_ui_font_warning("main.scene.json", &scene, &scene_path, &mut report);
        assert!(report.warnings.iter().any(|w| w.code == "NO_UI_FONT"));

        std::fs::create_dir_all(dir.join("assets/fonts")).unwrap();
        std::fs::write(dir.join("assets/fonts/ui.msdf.json"), "{}").unwrap();
        let mut report2 = ValidationReport::default();
        append_ui_font_warning("main.scene.json", &scene, &scene_path, &mut report2);
        assert!(report2.warnings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
