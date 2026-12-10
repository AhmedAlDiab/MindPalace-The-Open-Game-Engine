//! Structured validation of scene asset references.
//!
//! `mp validate` runs the schema checks first, then this module walks the
//! sprite, nine-slice and MSDF-text components and verifies that every
//! referenced atlas, frame, raw texture and glyph exists. Errors use the same
//! path-addressed [`ValidationReport`] shape as schema errors, so `--json`
//! output stays uniform.

use std::path::{Path, PathBuf};

use mp_schema::assets::{AtlasMeta, MsdfFontMeta};
use mp_schema::{Scene, ValidationReport};

/// Validate every asset referenced by `scene`.
///
/// `scene_path` is used to resolve relative atlas/font paths; the scene's own
/// directory is the base.
pub fn validate_scene_assets(scene: &Scene, scene_path: &Path) -> ValidationReport {
    let mut report = ValidationReport::default();
    let base = scene_path.parent().unwrap_or_else(|| Path::new("."));
    let file = scene_path.display().to_string();

    for (index, entity) in scene.root_entities.iter().enumerate() {
        let base_path = format!("$.root_entities[{index}].components");

        if let Some(sprite) = &entity.components.sprite_renderer {
            let path = format!("{base_path}.SpriteRenderer");
            check_atlas(
                &file,
                &path,
                base,
                &sprite.atlas,
                Some(&sprite.frame),
                None,
                &mut report,
            );
        }

        if let Some(nine) = &entity.components.nine_slice {
            let path = format!("{base_path}.NineSlice");
            check_atlas(
                &file,
                &path,
                base,
                &nine.atlas,
                Some(&nine.frame),
                Some(nine.border),
                &mut report,
            );
        }

        if let Some(text) = &entity.components.text_msdf {
            let path = format!("{base_path}.TextMsdf");
            check_font(&file, &path, base, &text.font, &text.text, &mut report);
        }
    }

    report
}

fn check_atlas(
    file: &str,
    path: &str,
    base: &Path,
    atlas_ref: &str,
    frame_name: Option<&str>,
    border: Option<[f32; 4]>,
    report: &mut ValidationReport,
) {
    let atlas_path = resolve(base, atlas_ref);
    let meta = match read_meta::<AtlasMeta>(file, &format!("{path}.atlas"), &atlas_path, report) {
        Some(meta) => meta,
        None => return,
    };

    if !check_texture(
        file,
        &format!("{path}.atlas"),
        &atlas_path,
        &meta.image,
        meta.width,
        meta.height,
        report,
    ) {
        return;
    }

    let Some(frame_name) = frame_name else {
        return;
    };
    let Some(frame) = meta.frames.get(frame_name) else {
        report.error(
            file,
            format!("{path}.frame"),
            "MISSING_ATLAS_FRAME",
            format!(
                "atlas `{}` has no frame `{frame_name}`",
                atlas_path.display()
            ),
        );
        return;
    };

    if frame.w == 0 || frame.h == 0 {
        report.error(
            file,
            format!("{path}.frame"),
            "EMPTY_ATLAS_FRAME",
            format!("frame `{frame_name}` has zero size"),
        );
    }

    if let Some(border) = border {
        let horizontal = border[0] + border[2];
        let vertical = border[1] + border[3];
        if horizontal > frame.w as f32 + 0.01 || vertical > frame.h as f32 + 0.01 {
            report.error(
                file,
                format!("{path}.border"),
                "INVALID_NINE_SLICE_BORDER",
                format!(
                    "border {horizontal}x{vertical} exceeds frame {}x{}",
                    frame.w, frame.h
                ),
            );
        }
    }
}

fn check_font(
    file: &str,
    path: &str,
    base: &Path,
    font_ref: &str,
    text: &str,
    report: &mut ValidationReport,
) {
    let font_path = resolve(base, font_ref);
    let meta = match read_meta::<MsdfFontMeta>(file, &format!("{path}.font"), &font_path, report) {
        Some(meta) => meta,
        None => return,
    };

    if !check_texture(
        file,
        &format!("{path}.font"),
        &font_path,
        &meta.image,
        meta.width,
        meta.height,
        report,
    ) {
        return;
    }

    if !(meta.size > 0.0 && meta.size <= 4096.0) {
        report.error(
            file,
            format!("{path}.font"),
            "INVALID_FONT_SIZE",
            format!("font size {} is outside 0..=4096", meta.size),
        );
    }
    if !(meta.px_range >= 0.5 && meta.px_range <= 64.0) {
        report.error(
            file,
            format!("{path}.font"),
            "INVALID_PX_RANGE",
            format!("px_range {} is outside 0.5..=64", meta.px_range),
        );
    }

    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !meta.glyphs.contains_key(&ch.to_string()) {
            report.error(
                file,
                format!("{path}.text"),
                "MISSING_GLYPH",
                format!(
                    "font `{}` has no glyph for `{ch}` (U+{:04X})",
                    font_path.display(),
                    ch as u32
                ),
            );
        }
    }
}

fn read_meta<T: serde::de::DeserializeOwned>(
    file: &str,
    path: &str,
    meta_path: &Path,
    report: &mut ValidationReport,
) -> Option<T> {
    let text = match std::fs::read_to_string(meta_path) {
        Ok(text) => text,
        Err(error) => {
            report.error(
                file,
                path,
                "MISSING_ASSET",
                format!("could not read {}: {error}", meta_path.display()),
            );
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(meta) => Some(meta),
        Err(error) => {
            report.error(
                file,
                path,
                "INVALID_ASSET_JSON",
                format!("{}: {error}", meta_path.display()),
            );
            None
        }
    }
}

fn check_texture(
    file: &str,
    path: &str,
    meta_path: &Path,
    image_name: &str,
    width: u32,
    height: u32,
    report: &mut ValidationReport,
) -> bool {
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        report.error(
            file,
            path,
            "BAD_TEXTURE_DIMENSIONS",
            format!("texture dimensions {width}x{height} are outside 1..=16384"),
        );
        return false;
    }

    let image_path = meta_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(image_name);
    let bytes = match std::fs::metadata(&image_path) {
        Ok(metadata) => metadata.len(),
        Err(error) => {
            report.error(
                file,
                path,
                "MISSING_TEXTURE",
                format!("could not read {}: {error}", image_path.display()),
            );
            return false;
        }
    };

    let expected = u64::from(width) * u64::from(height) * 4;
    if bytes != expected {
        report.error(
            file,
            path,
            "BAD_TEXTURE_DIMENSIONS",
            format!(
                "{} is {bytes} bytes, expected {expected} for {width}x{height} RGBA8",
                image_path.display()
            ),
        );
        return false;
    }
    true
}

fn resolve(base: &Path, reference: &str) -> PathBuf {
    let path = Path::new(reference);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::assets::AtlasFrame;
    use mp_schema::{
        Canvas, Components, EntityDef, NineSlice, SCENE_VERSION, SpriteRenderer, TextMsdf,
    };
    use std::collections::BTreeMap;

    fn scene_with(components: Components) -> Scene {
        Scene {
            version: SCENE_VERSION,
            name: "assets".to_owned(),
            demo_motion: false,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            canvas: Canvas {
                width: 100,
                height: 100,
                background: [0.0, 0.0, 0.0, 1.0],
            },
            root_entities: vec![EntityDef {
                id: Some(1),
                name: None,
                components,
            }],
        }
    }

    fn write_atlas(dir: &Path, frame: &str) {
        let mut frames = BTreeMap::new();
        frames.insert(
            frame.to_owned(),
            AtlasFrame {
                x: 0,
                y: 0,
                w: 2,
                h: 2,
            },
        );
        let meta = AtlasMeta {
            version: 1,
            image: "ui.rgba".to_owned(),
            width: 2,
            height: 2,
            frames,
        };
        std::fs::write(
            dir.join("ui.atlas.json"),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("ui.rgba"), vec![0u8; 16]).unwrap();
    }

    #[test]
    fn missing_frame_is_reported() {
        let dir = std::env::temp_dir().join("mp-assets-frame-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_atlas(&dir, "button");

        let scene = scene_with(Components {
            sprite_renderer: Some(SpriteRenderer {
                atlas: "ui.atlas.json".to_owned(),
                frame: "missing".to_owned(),
                color: [1.0; 4],
                z_layer: 0.0,
            }),
            ..Components::default()
        });
        let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "MISSING_ATLAS_FRAME")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_glyph_is_reported() {
        let dir = std::env::temp_dir().join("mp-assets-glyph-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = MsdfFontMeta {
            version: 1,
            image: "font.msdf.rgba".to_owned(),
            width: 2,
            height: 2,
            size: 32.0,
            px_range: 4.0,
            line_height: 40.0,
            glyphs: BTreeMap::new(),
        };
        std::fs::write(
            dir.join("font.msdf.json"),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("font.msdf.rgba"), vec![0u8; 16]).unwrap();

        let scene = scene_with(Components {
            text_msdf: Some(TextMsdf {
                font: "font.msdf.json".to_owned(),
                text: "A".to_owned(),
                size: 32.0,
                color: [1.0; 4],
                z_layer: 0.0,
                max_width: None,
                align: mp_schema::TextAlign::Left,
            }),
            ..Components::default()
        });
        let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "MISSING_GLYPH")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_texture_size_is_reported() {
        let dir = std::env::temp_dir().join("mp-assets-size-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_atlas(&dir, "button");
        // Corrupt the raw image so it no longer matches 2x2 RGBA.
        std::fs::write(dir.join("ui.rgba"), vec![0u8; 8]).unwrap();

        let scene = scene_with(Components {
            nine_slice: Some(NineSlice {
                atlas: "ui.atlas.json".to_owned(),
                frame: "button".to_owned(),
                border: [1.0, 1.0, 1.0, 1.0],
                color: [1.0; 4],
                z_layer: 0.0,
            }),
            ..Components::default()
        });
        let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "BAD_TEXTURE_DIMENSIONS")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
