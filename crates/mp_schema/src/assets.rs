//! Shared asset metadata for baked atlases and MSDF fonts.
//!
//! `mp bake atlas` writes an `.atlas.json` next to a raw `.rgba` image, and
//! `mp bake font` writes an `.msdf.json` next to a raw `.msdf.rgba` image.
//! Android only ever reads these JSON files plus the raw bytes: no PNG decoder
//! and no font parser are linked into the runtime. Keeping the metadata types
//! here means the host baker, the validator and the runtime loader all agree on
//! the exact schema.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

fn default_asset_version() -> u32 {
    1
}

/// One rectangle inside an atlas, in source pixels.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AtlasFrame {
    /// X component.
    pub x: u32,
    /// Y component.
    pub y: u32,
    /// W component (or width where applicable).
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Untrimmed source width, omitted when the sprite was not trimmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_w: Option<u32>,
    /// Untrimmed source height, omitted when the sprite was not trimmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_h: Option<u32>,
    /// Columns removed from the left of the source sprite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_x: Option<u32>,
    /// Rows removed from the top of the source sprite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_y: Option<u32>,
}

impl AtlasFrame {
    /// A frame with no trim metadata, so old atlas files stay byte-identical.
    pub fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            source_w: None,
            source_h: None,
            trim_x: None,
            trim_y: None,
        }
    }
}

/// Texture sampling filter mode recorded on `.atlas.json` metadata.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AtlasFilter {
    /// Bilinear filtering (default).
    #[default]
    Linear,
    /// Nearest-neighbor filtering for pixel-perfect sprites.
    Nearest,
}

fn is_default_atlas_filter(filter: &AtlasFilter) -> bool {
    *filter == AtlasFilter::Linear
}

/// Metadata for an `.atlas.json` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AtlasMeta {
    #[serde(default = "default_asset_version")]
    /// Version.
    pub version: u32,
    /// Raw image file name, relative to the JSON file.
    pub image: String,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Texture sampling filter (`"linear"` by default, `"nearest"` for pixel art).
    #[serde(default, skip_serializing_if = "is_default_atlas_filter")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub filter: AtlasFilter,
    #[serde(default)]
    /// Frames.
    pub frames: BTreeMap<String, AtlasFrame>,
}

impl Default for AtlasMeta {
    fn default() -> Self {
        Self {
            version: default_asset_version(),
            image: String::new(),
            width: 0,
            height: 0,
            filter: AtlasFilter::Linear,
            frames: BTreeMap::new(),
        }
    }
}

/// One glyph in an MSDF font atlas.
///
/// `x`/`y`/`w`/`h` address the glyph rectangle in the distance-field atlas.
/// `advance` is the horizontal advance and `offset_x`/`offset_y` are the
/// top-left of the glyph relative to the pen origin at the baseline, all in
/// pixels at the baked `size`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MsdfGlyph {
    /// X component.
    pub x: u32,
    /// Y component.
    pub y: u32,
    /// W component (or width where applicable).
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Advance.
    pub advance: f32,
    #[serde(default)]
    /// Offset X.
    pub offset_x: f32,
    #[serde(default)]
    /// Offset Y.
    pub offset_y: f32,
}

/// Metadata for an `.msdf.json` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MsdfFontMeta {
    #[serde(default = "default_asset_version")]
    /// Version.
    pub version: u32,
    /// Raw distance-field image file name, relative to the JSON file.
    pub image: String,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Em size the glyphs were baked at.
    pub size: f32,
    /// Distance-field range in atlas pixels.
    pub px_range: f32,
    /// Line height at the baked size.
    pub line_height: f32,
    /// Glyph table keyed by the UTF-8 character.
    #[serde(default)]
    pub glyphs: BTreeMap<String, MsdfGlyph>,
}

impl Default for MsdfFontMeta {
    fn default() -> Self {
        Self {
            version: default_asset_version(),
            image: String::new(),
            width: 0,
            height: 0,
            size: 0.0,
            px_range: 0.0,
            line_height: 0.0,
            glyphs: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_meta_round_trips() {
        let mut frames = BTreeMap::new();
        frames.insert("card".to_owned(), AtlasFrame::new(1, 2, 3, 4));
        let meta = AtlasMeta {
            version: 1,
            image: "ui.rgba".to_owned(),
            width: 64,
            height: 64,
            frames,
            filter: Default::default(),
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert!(!json.contains("\"filter\""));
        let parsed: AtlasMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, meta);
        assert_eq!(parsed.filter, AtlasFilter::Linear);

        let nearest = AtlasMeta {
            filter: AtlasFilter::Nearest,
            ..meta
        };
        let njson = serde_json::to_string(&nearest).unwrap();
        assert!(njson.contains("\"filter\":\"nearest\""));
        let nparsed: AtlasMeta = serde_json::from_str(&njson).unwrap();
        assert_eq!(nparsed.filter, AtlasFilter::Nearest);
    }

    #[test]
    fn msdf_meta_defaults_version() {
        let json = r#"{
            "image": "font.msdf.rgba",
            "width": 32,
            "height": 32,
            "size": 48.0,
            "px_range": 4.0,
            "line_height": 56.0,
            "glyphs": {}
        }"#;
        let meta: MsdfFontMeta = serde_json::from_str(json).unwrap();
        assert_eq!(meta.version, 1);
    }
}
