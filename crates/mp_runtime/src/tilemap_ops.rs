//! Runtime tilemap mutation and automatic Y-sorting helpers for top-down and 2.5D games.

use mp_core::StableId;
use mp_schema::{SpriteOptions, Tilemap, Transform};

use crate::GameApp;

/// Compute a deterministic, clamped integer sort depth key from world `y` and `scale`.
///
/// Returns `0` when either `y` or `scale` is non-finite.
pub fn y_sort_depth(y: f32, scale: f32) -> i32 {
    if !y.is_finite() || !scale.is_finite() {
        return 0;
    }
    let scaled = (f64::from(y) * f64::from(scale)).round();
    scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

impl GameApp {
    /// Return the character at `(col, row)` in `id`'s [`Tilemap`] component, if in bounds.
    pub fn tile_at(&self, id: StableId, col: usize, row: usize) -> Option<char> {
        let tilemap = self.world.get::<&Tilemap>(id).ok()?;
        let row_str = tilemap.rows.get(row)?;
        row_str.chars().nth(col)
    }

    /// Mutate the tile cell at `(col, row)` in `id`'s [`Tilemap`] component in place.
    ///
    /// Accepts printable ASCII (`0x20..=0x7e`) and rejects out-of-bounds indices,
    /// missing entities/tilemaps, or non-ASCII row cells without corrupting row lengths.
    pub fn set_tile(&mut self, id: StableId, col: usize, row: usize, key: char) -> bool {
        if !key.is_ascii() || !(0x20..=0x7e).contains(&(key as u8)) {
            return false;
        }
        let Ok(mut tilemap) = self.world.get::<&mut Tilemap>(id) else {
            return false;
        };
        let Some(row_str) = tilemap.rows.get_mut(row) else {
            return false;
        };
        if !row_str.is_ascii() || col >= row_str.len() {
            return false;
        }
        // SAFETY: `row_str` is validated ASCII and `key` is a single printable ASCII byte,
        // so replacing one byte in place preserves valid UTF-8 and exact row length.
        let bytes = unsafe { row_str.as_bytes_mut() };
        bytes[col] = key as u8;
        true
    }

    /// Add or replace a tilemap legend entry for `ch`.
    ///
    /// Accepts printable ASCII (`0x20..=0x7e`) except the reserved empty
    /// cells `' '` and `'.'`. Rejects empty frames, frames without a
    /// non-empty [`Tilemap::atlas`], missing entities/tilemaps and invalid
    /// characters. Existing `color` and `tag` fields are preserved.
    pub fn tilemap_set_legend(
        &mut self,
        id: StableId,
        ch: char,
        frame: Option<String>,
        solid: bool,
    ) -> bool {
        if !ch.is_ascii() || !(0x20..=0x7e).contains(&(ch as u8)) || matches!(ch, ' ' | '.') {
            return false;
        }
        let Ok(mut tilemap) = self.world.get::<&mut Tilemap>(id) else {
            return false;
        };
        if let Some(frame) = &frame {
            if frame.trim().is_empty() {
                return false;
            }
            if tilemap
                .atlas
                .as_deref()
                .is_none_or(|atlas| atlas.trim().is_empty())
            {
                return false;
            }
        }
        let mut key_buf = [0u8; 4];
        let key = ch.encode_utf8(&mut key_buf);
        let mut def = tilemap.legend.get(key).cloned().unwrap_or_default();
        def.frame = frame;
        def.solid = solid;
        tilemap.legend.insert(key.to_owned(), def);
        true
    }

    /// Update [`SpriteOptions::depth_hint`] from each entity's world `Transform.y * scale`.
    ///
    /// Inserts [`SpriteOptions`] when missing and preserves any existing `additive` flag.
    /// Skips entities that are missing, have no `Transform`, or have a non-finite `y`.
    /// Returns the number of entities updated.
    pub fn apply_y_sort(&mut self, entities: &[StableId], scale: f32) -> usize {
        let mut updated = 0usize;
        for &id in entities {
            let y = match self.world.get::<&Transform>(id) {
                Ok(tr) if tr.y.is_finite() => tr.y,
                _ => continue,
            };
            let depth = y_sort_depth(y, scale);
            if let Ok(mut opts) = self.world.get::<&mut SpriteOptions>(id) {
                opts.depth_hint = depth;
                updated += 1;
            } else if let Some(entity) = self.world.entity(id)
                && self
                    .world
                    .world_mut()
                    .insert_one(
                        entity,
                        SpriteOptions {
                            additive: false,
                            depth_hint: depth,
                            ..SpriteOptions::default()
                        },
                    )
                    .is_ok()
            {
                updated += 1;
            }
        }
        updated
    }
}

#[cfg(test)]
#[path = "tilemap_ops_tests.rs"]
mod tilemap_ops_tests;
