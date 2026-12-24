//! Structured validation of scene asset references.
//!
//! `mp validate` runs the schema checks first, then this module walks the
//! sprite, flipbook, nine-slice and MSDF-text components and verifies that every
//! referenced atlas, frame, raw texture and glyph exists. Errors use the same
//! path-addressed [ValidationReport] shape as schema errors, so `--json`
//! output stays uniform.

use std::path::Path;

use mp_platform::assets::project_root;
use mp_schema::{Scene, ValidationReport};

mod checks;

use checks::{AtlasCache, Frames, check_atlas, check_font, check_ui_image_any_atlas};

/// The project root plus the directory a reference is relative to.
#[derive(Clone, Copy)]
struct Scope<'a> {
    root: &'a Path,
    base: &'a Path,
}

/// Validate every asset referenced by `scene`.
///
/// `scene_path` locates the project root (the nearest `mindipalace.toml` /
/// `Cargo.toml`, else the scene's own directory) and the scene's directory is
/// the base for relative references. References that escape the root are
/// reported as `ASSET_OUTSIDE_PROJECT` rather than being read.
pub fn validate_scene_assets(scene: &Scene, scene_path: &Path) -> ValidationReport {
    let mut report = ValidationReport::default();
    let root = project_root(scene_path);
    // `resolve_within` reads a relative base as already root-relative, so the
    // base must be absolute when it comes from a caller-supplied scene path.
    let base = mp_platform::assets::absolute(scene_path.parent().unwrap_or_else(|| Path::new(".")));
    let file = scene_path.display().to_string();
    let scope = Scope {
        root: &root,
        base: &base,
    };

    let mut cache = AtlasCache::new();
    for (index, entity) in scene.root_entities.iter().enumerate() {
        if report.truncated() {
            return report;
        }
        let base_path = format!("$.root_entities[{index}].components");
        check_entity_assets(&file, &base_path, entity, scope, &mut cache, &mut report);
    }

    match mp_schema::expand_prefab_instances_with_paths(scene) {
        Ok(rows) => {
            for (row_path, entity) in rows {
                if report.truncated() {
                    break;
                }
                check_entity_assets(
                    &file,
                    &format!("{row_path}.components"),
                    &entity,
                    scope,
                    &mut cache,
                    &mut report,
                );
            }
        }
        Err(error) => {
            report.error(&file, "$.instances", "INVALID_PREFAB_INSTANCE", error);
        }
    }

    for (i, clip) in scene.flipbooks.iter().enumerate() {
        if report.truncated() {
            break;
        }
        check_atlas(
            &file,
            &format!("$.flipbooks[{i}]"),
            scope,
            &clip.atlas,
            Frames::Clip(&clip.frames),
            &mut cache,
            &mut report,
        );
    }

    if let Some(ui) = &scene.ui {
        let mut images = Vec::new();
        collect_ui_images("$.ui.root", &ui.root, &mut images);
        for (path, atlas, sprite) in &images {
            if report.truncated() {
                break;
            }
            if let Some(atlas) = atlas
                && !atlas.trim().is_empty()
            {
                check_atlas(
                    &file,
                    path,
                    scope,
                    atlas,
                    Frames::UiImage(sprite),
                    &mut cache,
                    &mut report,
                );
            }
        }
        for (path, atlas, sprite) in &images {
            if report.truncated() {
                break;
            }
            if atlas.is_none() && !sprite.trim().is_empty() {
                check_ui_image_any_atlas(&file, path, sprite, &cache, &mut report);
            }
        }
    }
    report
}

fn check_entity_assets(
    file: &str,
    base_path: &str,
    entity: &mp_schema::EntityDef,
    scope: Scope<'_>,
    cache: &mut AtlasCache,
    report: &mut ValidationReport,
) {
    if let Some(sprite) = &entity.components.sprite_renderer {
        let path = format!("{base_path}.SpriteRenderer");
        check_atlas(
            file,
            &path,
            scope,
            &sprite.atlas,
            Frames::Single(&sprite.frame, None),
            cache,
            report,
        );
    }

    if let Some(nine) = &entity.components.nine_slice {
        let path = format!("{base_path}.NineSlice");
        check_atlas(
            file,
            &path,
            scope,
            &nine.atlas,
            Frames::Single(&nine.frame, Some(nine.border)),
            cache,
            report,
        );
    }

    if let Some(text) = &entity.components.text_msdf {
        let path = format!("{base_path}.TextMsdf");
        check_font(file, &path, scope, &text.font, &text.text, report);
    }

    if let Some(tm) = &entity.components.tilemap
        && let Some(atlas) = tm.atlas.as_deref()
        && !atlas.trim().is_empty()
    {
        let frames: Vec<(&str, &str)> = tm
            .legend
            .iter()
            .filter_map(|(k, d)| d.frame.as_deref().map(|f| (k.as_str(), f)))
            .collect();
        check_atlas(
            file,
            &format!("{base_path}.Tilemap"),
            scope,
            atlas,
            Frames::Tilemap(&frames),
            cache,
            report,
        );
    }

    if let Some(mat) = &entity.components.material_2d
        && !mat.shader.trim().is_empty()
    {
        check_material_shader(
            file,
            &format!("{base_path}.Material2d.shader"),
            scope,
            &mat.shader,
            report,
        );
    }
}

fn collect_ui_images<'a>(
    path: &str,
    def: &'a mp_schema::WidgetDef,
    out: &mut Vec<(String, Option<&'a str>, &'a str)>,
) {
    let children = match def {
        mp_schema::WidgetDef::Image(img) => {
            out.push((path.to_owned(), img.atlas.as_deref(), &img.sprite));
            &[][..]
        }
        mp_schema::WidgetDef::Stack(s) => s.children.as_slice(),
        mp_schema::WidgetDef::Scroll(s) => s.children.as_slice(),
        mp_schema::WidgetDef::Modal(m) => m.children.as_slice(),
        mp_schema::WidgetDef::GridLayout(g) => g.children.as_slice(),
        _ => &[][..],
    };
    for (i, child) in children.iter().enumerate() {
        collect_ui_images(&format!("{path}.children[{i}]"), child, out);
    }
}

fn check_material_shader(
    file: &str,
    path: &str,
    scope: Scope<'_>,
    shader_ref: &str,
    report: &mut ValidationReport,
) {
    let resolved = match mp_platform::assets::resolve_within(scope.root, scope.base, shader_ref) {
        Ok(p) => p,
        Err(err) => {
            report.error(
                file,
                path,
                "ASSET_OUTSIDE_PROJECT",
                format!("shader `{shader_ref}` rejected: {err}"),
            );
            return;
        }
    };
    let physical = scope.root.join(&resolved);
    let src = match std::fs::read_to_string(&physical) {
        Ok(s) => s,
        Err(err) => {
            report.error(
                file,
                path,
                "MISSING_ASSET",
                format!("could not read shader `{shader_ref}`: {err}"),
            );
            return;
        }
    };
    if src.len() > mp_schema::MAX_MATERIAL_SHADER_BYTES {
        report.error(
            file,
            path,
            "SHADER_TOO_LARGE",
            format!(
                "shader `{shader_ref}` exceeds {} bytes",
                mp_schema::MAX_MATERIAL_SHADER_BYTES
            ),
        );
    } else if src.trim().is_empty() || !src.contains("fn fs_material") {
        report.error(
            file,
            path,
            "INVALID_SHADER",
            format!("shader `{shader_ref}` must define `fn fs_material`"),
        );
    }
}
