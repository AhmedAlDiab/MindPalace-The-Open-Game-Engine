//! Compact ASCII + legend tilemap component for Scene v1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Maximum number of rows or columns allowed in a [`Tilemap`].
pub const MAX_TILEMAP_DIM: usize = 512;
/// Maximum total cells across all rows in a [`Tilemap`].
pub const MAX_TILEMAP_CELLS: usize = 65_536;

/// Definition of one ASCII legend entry inside a [`Tilemap`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TileDef {
    /// Atlas frame name (requires [`Tilemap::atlas`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    /// Optional sRGB tint or solid-fill color `[r, g, b, a]` in `0..=1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 4]>,
    /// Whether this tile blocks movement, AABB queries, and raycasts.
    #[serde(default)]
    pub solid: bool,
    /// Optional gameplay tag returned by collision queries.
    #[serde(default)]
    pub tag: u16,
}

/// Batched ASCII + legend tilemap positioned by the entity's `Transform`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Tilemap {
    /// Optional `.atlas.json` path relative to the scene or project assets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atlas: Option<String>,
    /// Logical width and height of one tile before entity scale.
    pub tile_size: [f32; 2],
    /// Draw-order layer; larger values draw later.
    #[serde(default)]
    pub z_layer: f32,
    /// Mapping from single printable ASCII character to [`TileDef`].
    pub legend: BTreeMap<String, TileDef>,
    /// Row-major ASCII grid strings. `' '` and `'.'` default to empty air.
    pub rows: Vec<String>,
}
