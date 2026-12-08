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
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Metadata for an `.atlas.json` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AtlasMeta {
    #[serde(default = "default_asset_version")]
    pub version: u32,
    /// Raw image file name, relative to the JSON file.
    pub image: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub frames: BTreeMap<String, AtlasFrame>,
}

impl Default for AtlasMeta {
    fn default() -> Self {
        Self {
            version: default_asset_version(),
            image: String::new(),
            width: 0,
            height: 0,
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
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub advance: f32,
    #[serde(default)]
    pub offset_x: f32,
    #[serde(default)]
    pub offset_y: f32,
}

/// Metadata for an `.msdf.json` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MsdfFontMeta {
    #[serde(default = "default_asset_version")]
    pub version: u32,
    /// Raw distance-field image file name, relative to the JSON file.
    pub image: String,
    pub width: u32,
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
        frames.insert(
            "card".to_owned(),
            AtlasFrame {
                x: 1,
                y: 2,
                w: 3,
                h: 4,
            },
        );
        let meta = AtlasMeta {
            version: 1,
            image: "ui.rgba".to_owned(),
            width: 64,
            height: 64,
            frames,
        };
        let json = serde_json::to_string(&meta).unwrap();
        let parsed: AtlasMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, meta);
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
