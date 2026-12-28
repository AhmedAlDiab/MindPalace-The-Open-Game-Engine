//! Pure-Rust inspector for baked MSDF font artifacts (`.msdf.json` + `.msdf.rgba`).

use std::path::{Component, Path, PathBuf};

use mp_schema::assets::MsdfFontMeta;
use serde::{Deserialize, Serialize};

/// Validation and budget summary returned by [`inspect_font_file`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontInspectReport {
    /// Artifact format identifier (`"msdf"`).
    pub format: String,
    /// Schema version from the font metadata.
    pub version: u32,
    /// Byte size of the `.msdf.json` metadata file.
    pub json_bytes: u64,
    /// Byte size of the sibling `.msdf.rgba` (or `.png`) image file.
    pub image_bytes: u64,
    /// Combined byte size of JSON metadata and sibling image.
    pub total_bytes: u64,
    /// Atlas width in pixels.
    pub width: u32,
    /// Atlas height in pixels.
    pub height: u32,
    /// Total glyph entries recorded in the metadata.
    pub glyph_count: usize,
    /// Glyphs with non-zero atlas rectangle (`w > 0 && h > 0`).
    pub drawable_glyphs: usize,
    /// Em size in pixels.
    pub size: f32,
    /// Signed-distance field pixel range.
    pub px_range: f32,
    /// Lowest Unicode scalar value in the glyph map, if non-empty.
    pub codepoint_min: Option<u32>,
    /// Highest Unicode scalar value in the glyph map, if non-empty.
    pub codepoint_max: Option<u32>,
    /// Whether every glyph rectangle fits inside the atlas dimensions.
    pub bounds_ok: bool,
    /// Lowercase hex SHA-256 over the JSON metadata bytes followed by image bytes.
    pub sha256: String,
}

/// Inspect a baked `.msdf.json` font artifact and its sibling image file.
pub fn inspect_font_file(path: impl AsRef<Path>) -> Result<FontInspectReport, String> {
    let path = path.as_ref();
    let json_bytes =
        std::fs::read(path).map_err(|err| format!("could not read {}: {err}", path.display()))?;
    let meta: MsdfFontMeta = serde_json::from_slice(&json_bytes)
        .map_err(|err| format!("invalid font metadata {}: {err}", path.display()))?;
    let image_path = resolve_sibling(path, &meta.image)?;
    let image_bytes = std::fs::read(&image_path)
        .map_err(|err| format!("could not read font image {}: {err}", image_path.display()))?;
    let is_rgba = image_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("rgba"));
    inspect_font_parts(&meta, &json_bytes, &image_bytes, is_rgba)
}

/// Validate parsed font metadata alongside its raw JSON and image bytes.
pub fn inspect_font_parts(
    meta: &MsdfFontMeta,
    json_bytes: &[u8],
    image_bytes: &[u8],
    expect_rgba_size: bool,
) -> Result<FontInspectReport, String> {
    if meta.version != 1 {
        return Err(format!(
            "unsupported font metadata version {} (expected 1)",
            meta.version
        ));
    }
    if meta.width == 0 || meta.height == 0 || meta.width > 16_384 || meta.height > 16_384 {
        return Err(format!(
            "font atlas dimensions {}x{} are outside 1..=16384",
            meta.width, meta.height
        ));
    }
    if !meta.size.is_finite() || meta.size <= 0.0 {
        return Err(format!("invalid font size {}", meta.size));
    }
    if !meta.px_range.is_finite() || meta.px_range <= 0.0 {
        return Err(format!("invalid font px_range {}", meta.px_range));
    }
    if !meta.line_height.is_finite() {
        return Err(format!("invalid font line_height {}", meta.line_height));
    }
    if expect_rgba_size {
        let expected = u64::from(meta.width) * u64::from(meta.height) * 4;
        if image_bytes.len() as u64 != expected {
            return Err(format!(
                "font image byte size {} does not match expected {expected} for {}x{} RGBA8",
                image_bytes.len(),
                meta.width,
                meta.height
            ));
        }
    }

    let mut codepoint_min: Option<u32> = None;
    let mut codepoint_max: Option<u32> = None;
    let mut drawable_glyphs = 0usize;
    let mut bounds_ok = true;

    for (key, glyph) in &meta.glyphs {
        let mut chars = key.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return Err(format!("font glyph key {key:?} is not a single character"));
        };
        let cp = ch as u32;
        codepoint_min = Some(codepoint_min.map_or(cp, |m| m.min(cp)));
        codepoint_max = Some(codepoint_max.map_or(cp, |m| m.max(cp)));
        if !glyph.advance.is_finite() || !glyph.offset_x.is_finite() || !glyph.offset_y.is_finite()
        {
            return Err(format!("glyph U+{cp:04X} contains non-finite metrics"));
        }
        let right = u64::from(glyph.x) + u64::from(glyph.w);
        let bottom = u64::from(glyph.y) + u64::from(glyph.h);
        if right > u64::from(meta.width) || bottom > u64::from(meta.height) {
            bounds_ok = false;
        }
        if glyph.w > 0 && glyph.h > 0 {
            drawable_glyphs += 1;
        }
    }

    let json_len = json_bytes.len() as u64;
    let img_len = image_bytes.len() as u64;
    let sha256 = crate::sha256::sha256_hex(&[json_bytes, image_bytes]);
    Ok(FontInspectReport {
        format: "msdf".to_owned(),
        version: meta.version,
        json_bytes: json_len,
        image_bytes: img_len,
        total_bytes: json_len + img_len,
        width: meta.width,
        height: meta.height,
        glyph_count: meta.glyphs.len(),
        drawable_glyphs,
        size: meta.size,
        px_range: meta.px_range,
        codepoint_min,
        codepoint_max,
        bounds_ok,
        sha256,
    })
}

fn resolve_sibling(meta_path: &Path, raw_name: &str) -> Result<PathBuf, String> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err("font metadata image path is empty".to_owned());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "font metadata image path escapes directory: {trimmed}"
        ));
    }
    let parent = meta_path.parent().unwrap_or_else(|| Path::new("."));
    Ok(parent.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::assets::MsdfGlyph;
    use std::collections::BTreeMap;

    #[test]
    fn validates_font_bounds_and_codepoints() {
        let mut glyphs = BTreeMap::new();
        glyphs.insert(
            "A".to_owned(),
            MsdfGlyph {
                x: 0,
                y: 0,
                w: 4,
                h: 4,
                advance: 8.0,
                offset_x: 0.0,
                offset_y: 0.0,
            },
        );
        let meta = MsdfFontMeta {
            version: 1,
            image: "f.msdf.rgba".to_owned(),
            width: 8,
            height: 8,
            size: 32.0,
            px_range: 4.0,
            line_height: 36.0,
            glyphs,
        };
        let img = vec![0u8; 8 * 8 * 4];
        let report = inspect_font_parts(&meta, b"{}", &img, true).unwrap();
        assert!(report.bounds_ok);
        assert_eq!(report.glyph_count, 1);
        assert_eq!(report.codepoint_min, Some('A' as u32));
        assert_eq!(report.codepoint_max, Some('A' as u32));
        assert_eq!(report.sha256.len(), 64);
    }

    #[test]
    fn flags_out_of_bounds_glyph_and_rejects_bad_size() {
        let mut glyphs = BTreeMap::new();
        glyphs.insert(
            "B".to_owned(),
            MsdfGlyph {
                x: 6,
                y: 0,
                w: 4,
                h: 4,
                advance: 8.0,
                offset_x: 0.0,
                offset_y: 0.0,
            },
        );
        let meta = MsdfFontMeta {
            version: 1,
            image: "f.msdf.rgba".to_owned(),
            width: 8,
            height: 8,
            size: 32.0,
            px_range: 4.0,
            line_height: 36.0,
            glyphs,
        };
        let img = vec![0u8; 8 * 8 * 4];
        let report = inspect_font_parts(&meta, b"{}", &img, true).unwrap();
        assert!(!report.bounds_ok);
        assert!(inspect_font_parts(&meta, b"{}", &[0u8; 4], true).is_err());
    }
}
