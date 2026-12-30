//! Pure-Rust inspector for baked atlas artifacts (`.atlas.json` + `.rgba`).

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use mp_schema::assets::AtlasMeta;
use serde::{Deserialize, Serialize};

/// Validation and budget summary returned by [`inspect_atlas_file`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AtlasInspectReport {
    /// Artifact format identifier (`"atlas"`).
    pub format: String,
    /// Schema version from the atlas metadata.
    pub version: u32,
    /// Byte size of the `.atlas.json` metadata file.
    pub json_bytes: u64,
    /// Byte size of the sibling `.rgba` image file.
    pub image_bytes: u64,
    /// Combined byte size of JSON metadata and sibling image.
    pub total_bytes: u64,
    /// Atlas page width in pixels.
    pub width: u32,
    /// Atlas page height in pixels.
    pub height: u32,
    /// Number of sprite frames recorded in the atlas.
    pub sprite_count: usize,
    /// Percentage of atlas pixels covered by frame rectangles (`0.0..=100.0`).
    pub utilization_pct: f64,
    /// Number of frames sharing an identical `(x, y, w, h)` rectangle.
    pub duplicate_rects: usize,
    /// Number of frames extending beyond the atlas dimensions.
    pub out_of_bounds_rects: usize,
    /// Lowercase hex SHA-256 over the JSON metadata bytes followed by image bytes.
    pub sha256: String,
}

/// Inspect a baked `.atlas.json` artifact and its sibling `.rgba` image file.
pub fn inspect_atlas_file(path: impl AsRef<Path>) -> Result<AtlasInspectReport, String> {
    let path = path.as_ref();
    let json_bytes =
        std::fs::read(path).map_err(|err| format!("could not read {}: {err}", path.display()))?;
    let meta: AtlasMeta = serde_json::from_slice(&json_bytes)
        .map_err(|err| format!("invalid atlas metadata {}: {err}", path.display()))?;
    let image_path = resolve_sibling(path, &meta.image)?;
    let image_bytes = std::fs::read(&image_path)
        .map_err(|err| format!("could not read atlas image {}: {err}", image_path.display()))?;
    let is_rgba = image_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("rgba"));
    inspect_atlas_parts(&meta, &json_bytes, &image_bytes, is_rgba)
}

/// Validate parsed atlas metadata alongside its raw JSON and image bytes.
pub fn inspect_atlas_parts(
    meta: &AtlasMeta,
    json_bytes: &[u8],
    image_bytes: &[u8],
    expect_rgba_size: bool,
) -> Result<AtlasInspectReport, String> {
    if meta.version != 1 {
        return Err(format!(
            "unsupported atlas metadata version {} (expected 1)",
            meta.version
        ));
    }
    if meta.width == 0 || meta.height == 0 {
        return Err(format!(
            "atlas dimensions {}x{} must be positive",
            meta.width, meta.height
        ));
    }
    if expect_rgba_size {
        let expected = u64::from(meta.width) * u64::from(meta.height) * 4;
        if image_bytes.len() as u64 != expected {
            return Err(format!(
                "atlas image byte size {} does not match expected {expected} for {}x{} RGBA8",
                image_bytes.len(),
                meta.width,
                meta.height
            ));
        }
    }

    let mut seen_rects = BTreeSet::new();
    let mut duplicate_rects = 0usize;
    let mut out_of_bounds_rects = 0usize;
    let mut area_sum = 0u64;

    for (name, frame) in &meta.frames {
        if frame.w == 0 || frame.h == 0 {
            return Err(format!(
                "atlas frame {name:?} has zero dimension ({}x{})",
                frame.w, frame.h
            ));
        }
        let key = (frame.x, frame.y, frame.w, frame.h);
        if !seen_rects.insert(key) {
            duplicate_rects += 1;
        }
        let right = u64::from(frame.x) + u64::from(frame.w);
        let bottom = u64::from(frame.y) + u64::from(frame.h);
        if right > u64::from(meta.width) || bottom > u64::from(meta.height) {
            out_of_bounds_rects += 1;
        }
        area_sum = area_sum.saturating_add(u64::from(frame.w) * u64::from(frame.h));
    }

    let total_area = (u64::from(meta.width) * u64::from(meta.height)) as f64;
    let raw_pct = (area_sum as f64 / total_area) * 100.0;
    let utilization_pct = (raw_pct * 100.0).round() / 100.0;
    let json_len = json_bytes.len() as u64;
    let img_len = image_bytes.len() as u64;
    let sha256 = crate::sha256::sha256_hex(&[json_bytes, image_bytes]);

    Ok(AtlasInspectReport {
        format: "atlas".to_owned(),
        version: meta.version,
        json_bytes: json_len,
        image_bytes: img_len,
        total_bytes: json_len + img_len,
        width: meta.width,
        height: meta.height,
        sprite_count: meta.frames.len(),
        utilization_pct,
        duplicate_rects,
        out_of_bounds_rects,
        sha256,
    })
}

fn resolve_sibling(meta_path: &Path, raw_name: &str) -> Result<PathBuf, String> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err("atlas metadata image path is empty".to_owned());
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
            "atlas metadata image path escapes directory: {trimmed}"
        ));
    }
    let parent = meta_path.parent().unwrap_or_else(|| Path::new("."));
    Ok(parent.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::assets::AtlasFrame;
    use std::collections::BTreeMap;

    #[test]
    fn reports_utilization_duplicates_and_oob() {
        let mut frames = BTreeMap::new();
        frames.insert("a".to_owned(), AtlasFrame::new(0, 0, 4, 4));
        frames.insert("b".to_owned(), AtlasFrame::new(0, 0, 4, 4));
        frames.insert("c".to_owned(), AtlasFrame::new(6, 0, 4, 4));
        let meta = AtlasMeta {
            version: 1,
            image: "a.rgba".to_owned(),
            width: 8,
            height: 8,
            frames,
            filter: Default::default(),
        };
        let img = vec![0u8; 8 * 8 * 4];
        let report = inspect_atlas_parts(&meta, b"{}", &img, true).unwrap();
        assert_eq!(report.sprite_count, 3);
        assert_eq!(report.duplicate_rects, 1);
        assert_eq!(report.out_of_bounds_rects, 1);
        assert!((report.utilization_pct - 75.0).abs() < 0.01);
        assert_eq!(report.sha256.len(), 64);
    }

    #[test]
    fn rejects_zero_dimension_frame_and_bad_image_len() {
        let mut frames = BTreeMap::new();
        frames.insert("bad".to_owned(), AtlasFrame::new(0, 0, 0, 4));
        let meta = AtlasMeta {
            version: 1,
            image: "a.rgba".to_owned(),
            width: 8,
            height: 8,
            frames,
            filter: Default::default(),
        };
        let img = vec![0u8; 8 * 8 * 4];
        assert!(inspect_atlas_parts(&meta, b"{}", &img, true).is_err());
        assert!(inspect_atlas_parts(&meta, b"{}", &[0u8; 4], true).is_err());
    }
}
