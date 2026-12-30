//! Scene-vs-font UI glyph coverage checks and deterministic project-wide multi-scene discovery.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mp_schema::assets::MsdfFontMeta;
use mp_schema::{Scene, ValidationError, ValidationReport, WidgetDef};

#[cfg(test)]
#[path = "validate_project_tests.rs"]
mod tests;

/// Summary of one secondary scene validated during `mp validate <project_dir>`.
pub(crate) struct SecondarySceneCheck {
    pub(crate) file: String,
    pub(crate) report: ValidationReport,
}

/// Check every non-whitespace character in UI widget text/labels against the resolved `.msdf.json`
/// font glyph map and push `MISSING_GLYPH` errors for uncovered codepoints.
pub(crate) fn validate_ui_glyph_coverage(
    file: &str,
    scene: &Scene,
    scene_path: &Path,
    report: &mut ValidationReport,
) {
    let Some(ui) = scene.ui.as_ref() else {
        return;
    };
    let mut texts: Vec<(String, &str)> = Vec::new();
    collect_widget_texts(&ui.root, "$.ui.root", &mut texts);
    if texts.is_empty() {
        return;
    }
    let Some(font_path) = resolve_ui_font(scene, scene_path) else {
        return;
    };
    let Ok(raw) = fs::read_to_string(&font_path) else {
        return;
    };
    let Ok(meta) = serde_json::from_str::<MsdfFontMeta>(&raw) else {
        return;
    };
    let root = mp_platform::assets::project_root(scene_path);
    let font_label = font_path
        .strip_prefix(&root)
        .unwrap_or(&font_path)
        .to_string_lossy()
        .replace('\\', "/");

    for (path, text) in texts {
        let mut missing = BTreeSet::new();
        for ch in text.chars() {
            if !ch.is_whitespace() && !meta.glyphs.contains_key(&ch.to_string()) {
                missing.insert(ch);
            }
        }
        for ch in missing {
            report.errors.push(ValidationError {
                code: "MISSING_GLYPH".to_owned(),
                file: file.to_owned(),
                path: path.clone(),
                message: format!(
                    "font `{font_label}` has no glyph for `{ch}` (U+{:04X})",
                    ch as u32
                ),
                hint: "re-bake the font with `mp bake font --charset ...` to include the missing glyph(s)".to_owned(),
            });
        }
    }
}

fn collect_widget_texts<'a>(widget: &'a WidgetDef, path: &str, out: &mut Vec<(String, &'a str)>) {
    match widget {
        WidgetDef::Text(t) => {
            if !t.text.is_empty() {
                let tag = widget_label(path, t.name.as_deref(), "text");
                out.push((tag, &t.text));
            }
        }
        WidgetDef::Button(b) => {
            if !b.label.is_empty() {
                let tag = widget_label(path, b.name.as_deref(), "label");
                out.push((tag, &b.label));
            }
        }
        WidgetDef::Toggle(t) => {
            if !t.label.is_empty() {
                let tag = widget_label(path, t.name.as_deref(), "label");
                out.push((tag, &t.label));
            }
        }
        WidgetDef::Badge(b) => {
            if !b.label.is_empty() {
                let tag = widget_label(path, b.name.as_deref(), "label");
                out.push((tag, &b.label));
            }
        }
        WidgetDef::Stack(s) => {
            for (i, child) in s.children.iter().enumerate() {
                collect_widget_texts(child, &format!("{path}.children[{i}]"), out);
            }
        }
        WidgetDef::Scroll(s) => {
            for (i, child) in s.children.iter().enumerate() {
                collect_widget_texts(child, &format!("{path}.children[{i}]"), out);
            }
        }
        WidgetDef::Modal(m) => {
            for (i, child) in m.children.iter().enumerate() {
                collect_widget_texts(child, &format!("{path}.children[{i}]"), out);
            }
        }
        WidgetDef::GridLayout(g) => {
            for (i, child) in g.children.iter().enumerate() {
                collect_widget_texts(child, &format!("{path}.children[{i}]"), out);
            }
        }
        WidgetDef::Image(_)
        | WidgetDef::Slider(_)
        | WidgetDef::ProgressBar(_)
        | WidgetDef::Gauge(_)
        | WidgetDef::RadialDial(_) => {}
    }
}

fn widget_label(path: &str, name: Option<&str>, field: &str) -> String {
    match name.filter(|n| !n.is_empty()) {
        Some(n) => format!("{path}({n}).{field}"),
        None => format!("{path}.{field}"),
    }
}

fn resolve_ui_font(scene: &Scene, scene_path: &Path) -> Option<PathBuf> {
    let root = mp_platform::assets::project_root(scene_path);
    let scene_dir = scene_path.parent().unwrap_or(&root);
    let resolve = |reference: &str| {
        mp_platform::assets::resolve_within(&root, scene_dir, reference)
            .ok()
            .map(|rel| root.join(rel))
            .filter(|p| p.is_file())
    };
    if let Some(theme_font) = scene
        .ui
        .as_ref()
        .and_then(|ui| ui.theme.as_ref())
        .and_then(|t| t.font.as_deref())
        && let Some(path) = resolve(theme_font)
    {
        return Some(path);
    }
    for entity in &scene.root_entities {
        if let Some(text) = &entity.components.text_msdf
            && let Some(path) = resolve(&text.font)
        {
            return Some(path);
        }
    }
    for dir in [root.join("assets/fonts"), scene_dir.join("fonts")] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".msdf.json"))
            })
            .collect();
        candidates.sort();
        if let Some(first) = candidates.into_iter().next() {
            return Some(first);
        }
    }
    None
}

/// Discover every `*.scene.json` and `*.scene3d.json` under `root` in sorted deterministic order,
/// excluding build/cache/golden directories and symlinks.
pub(crate) fn discover_project_scenes(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    walk_scenes(root, root, &mut found);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, path)| path).collect()
}

fn is_excluded_dir(rel: &str, name: &str) -> bool {
    matches!(
        name,
        "target" | "dist" | ".gradle" | ".mp" | ".git" | "goldens"
    ) || rel == "android/app/build"
        || rel.ends_with("/android/app/build")
}

fn walk_scenes(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            if !is_excluded_dir(&rel, &name) {
                walk_scenes(root, &path, out);
            }
        } else if meta.is_file()
            && (name.ends_with(".scene.json") || name.ends_with(".scene3d.json"))
        {
            out.push((rel, path));
        }
    }
}

/// Validate a secondary scene file discovered during project-wide validation.
pub(crate) fn validate_secondary_scene(
    scene_path: &Path,
    project_root: &Path,
) -> SecondarySceneCheck {
    let file = scene_path
        .strip_prefix(project_root)
        .unwrap_or(scene_path)
        .to_string_lossy()
        .replace('\\', "/");
    let text = match fs::read_to_string(scene_path) {
        Ok(t) => t,
        Err(err) => {
            let mut report = ValidationReport::default();
            report.error(
                &file,
                "$",
                "UNREADABLE_ASSET",
                format!("could not read {file}: {err}"),
            );
            return SecondarySceneCheck { file, report };
        }
    };
    if file.ends_with(".scene3d.json") {
        let report = match mp_schema::scene3d::validate_scene_3d(&file, &text) {
            Ok(_) => ValidationReport::default(),
            Err(report) => report,
        };
        return SecondarySceneCheck { file, report };
    }
    match mp_schema::validate_scene_with_warnings(&file, &text) {
        Ok((scene, mut schema_warnings)) => {
            let mut report = mp_tools::validate_scene_assets(&scene, scene_path);
            if !schema_warnings.is_empty() {
                schema_warnings.append(&mut report.warnings);
                report.warnings = schema_warnings;
            }
            validate_ui_glyph_coverage(&file, &scene, scene_path, &mut report);
            SecondarySceneCheck { file, report }
        }
        Err(report) => SecondarySceneCheck { file, report },
    }
}
