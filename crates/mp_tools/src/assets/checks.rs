//! Per-asset checks called by the scene walk in `super`.

use std::path::{Path, PathBuf};

use mp_platform::assets::{AssetPathError, resolve_within};
use mp_schema::ValidationReport;
use mp_schema::assets::{AtlasMeta, MsdfFontMeta};

use super::Scope;

pub(super) type AtlasCache = std::collections::HashMap<PathBuf, Option<AtlasMeta>>;

pub(super) enum Frames<'a> {
    Single(&'a str, Option<[f32; 4]>),
    Clip(&'a [String]),
    UiImage(&'a str),
    Tilemap(&'a [(&'a str, &'a str)]),
}

pub(super) fn check_atlas(
    file: &str,
    path: &str,
    scope: Scope<'_>,
    atlas_ref: &str,
    frames: Frames<'_>,
    cache: &mut AtlasCache,
    report: &mut ValidationReport,
) {
    let Ok((relative, physical)) = contained(file, path, scope, atlas_ref, report) else {
        return;
    };
    let Some(meta) = cache.entry(physical.clone()).or_insert_with(|| {
        let field = format!("{path}.atlas");
        let meta = read_meta::<AtlasMeta>(file, &field, &physical, report)?;
        check_texture(
            file,
            &field,
            Scope {
                root: scope.root,
                base: &relative,
            },
            &meta.image,
            meta.width,
            meta.height,
            report,
        )
        .then_some(meta)
    }) else {
        return;
    };
    let count = match frames {
        Frames::Single(..) | Frames::UiImage(..) => 1,
        Frames::Clip(names) => names.len(),
        Frames::Tilemap(pairs) => pairs.len(),
    };
    for index in 0..count {
        if report.truncated() {
            break;
        }
        let (frame_name, frame_path, border) = match frames {
            Frames::Single(name, border) => (name, format!("{path}.frame"), border),
            Frames::UiImage(name) => (name, format!("{path}.sprite"), None),
            Frames::Clip(names) => (
                names[index].as_str(),
                format!("{path}.frames[{index}]"),
                None,
            ),
            Frames::Tilemap(pairs) => (
                pairs[index].1,
                format!("{path}.legend.{}.frame", pairs[index].0),
                None,
            ),
        };
        let Some(frame) = meta.frames.get(frame_name) else {
            report.error(
                file,
                frame_path,
                "MISSING_ATLAS_FRAME",
                format!("atlas `{}` has no frame `{frame_name}`", atlas_ref),
            );
            continue;
        };

        if frame.w == 0 || frame.h == 0 {
            report.error(
                file,
                frame_path.clone(),
                "EMPTY_ATLAS_FRAME",
                format!("frame `{frame_name}` has zero size"),
            );
        }
        if frame.x.saturating_add(frame.w) > meta.width
            || frame.y.saturating_add(frame.h) > meta.height
        {
            report.error(
                file,
                frame_path,
                "ATLAS_FRAME_OUT_OF_BOUNDS",
                format!(
                    "frame `{frame_name}` ({}+{}x{}+{}) exceeds atlas {}x{}",
                    frame.x, frame.w, frame.y, frame.h, meta.width, meta.height
                ),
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
}

pub(super) fn check_ui_image_any_atlas(
    file: &str,
    path: &str,
    sprite: &str,
    cache: &AtlasCache,
    report: &mut ValidationReport,
) {
    let found = cache.values().flatten().any(|meta| {
        meta.frames.get(sprite).is_some_and(|frame| {
            frame.w > 0
                && frame.h > 0
                && frame.x.saturating_add(frame.w) <= meta.width
                && frame.y.saturating_add(frame.h) <= meta.height
        })
    });
    if !found {
        report.error(
            file,
            format!("{path}.sprite"),
            "MISSING_ATLAS_FRAME",
            format!("no loaded scene atlas has valid frame `{sprite}`"),
        );
    }
}
pub(super) fn check_font(
    file: &str,
    path: &str,
    scope: Scope<'_>,
    font_ref: &str,
    text: &str,
    report: &mut ValidationReport,
) {
    let Ok((font_relative, font_path)) = contained(file, path, scope, font_ref, report) else {
        return;
    };
    let meta = match read_meta::<MsdfFontMeta>(file, &format!("{path}.font"), &font_path, report) {
        Some(meta) => meta,
        None => return,
    };

    if !check_texture(
        file,
        &format!("{path}.font"),
        Scope {
            root: scope.root,
            base: &font_relative,
        },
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
    if !(meta.line_height.is_finite() && meta.line_height > 0.0) {
        report.error(
            file,
            format!("{path}.font"),
            "INVALID_FONT_META",
            format!(
                "line_height {} must be finite and positive",
                meta.line_height
            ),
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
    scope: Scope<'_>,
    image_name: &str,
    width: u32,
    height: u32,
    report: &mut ValidationReport,
) -> bool {
    let Some(expected) = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        report.error(
            file,
            path,
            "BAD_TEXTURE_DIMENSIONS",
            format!("texture byte count overflows for {width}x{height} RGBA8"),
        );
        return false;
    };
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        report.error(
            file,
            path,
            "BAD_TEXTURE_DIMENSIONS",
            format!("texture dimensions {width}x{height} are outside 1..=16384"),
        );
        return false;
    }

    // The meta's own `image` field is scene data too: it must stay in the root,
    // relative to the meta's own directory.
    let base = scope.base.parent().unwrap_or_else(|| Path::new("."));
    let Ok((_, image_path)) = contained(
        file,
        path,
        Scope {
            root: scope.root,
            base,
        },
        image_name,
        report,
    ) else {
        return false;
    };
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

/// Resolve `reference` inside the project root.
///
/// Returns the root-relative path (used to resolve the meta's own `image`) and
/// the physical path used for filesystem checks. An escaping reference is
/// reported as `ASSET_OUTSIDE_PROJECT` and yields `Err(())`.
fn contained(
    file: &str,
    path: &str,
    scope: Scope<'_>,
    reference: &str,
    report: &mut ValidationReport,
) -> Result<(PathBuf, PathBuf), ()> {
    match resolve_within(scope.root, scope.base, reference) {
        Ok(relative) => {
            let physical = scope.root.join(&relative);
            Ok((relative, physical))
        }
        Err(error) => {
            report.error(
                file,
                path,
                "ASSET_OUTSIDE_PROJECT",
                describe(reference, error),
            );
            Err(())
        }
    }
}

/// One-line explanation for a rejected reference.
fn describe(reference: &str, error: AssetPathError) -> String {
    format!("`{reference}`: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_byte_count_overflow_is_validation_error() {
        let mut report = ValidationReport::default();
        assert!(!check_texture(
            "scene.json",
            "$.texture",
            Scope {
                root: Path::new("."),
                base: Path::new("."),
            },
            "missing.rgba",
            u32::MAX,
            u32::MAX,
            &mut report,
        ));
        assert_eq!(report.errors[0].code, "BAD_TEXTURE_DIMENSIONS");
        assert!(report.errors[0].message.contains("overflows"));
    }
}
