//! Font and atlas lookup helpers plus text measurement on [`GameApp`].

use mp_platform::AssetSource;
use mp_render_2d::{frame_uv, measure_text_bounds};
use mp_schema::assets::MsdfFontMeta;
use std::path::{Path, PathBuf};

use crate::{BuildError, FontAsset, GameApp, resolve_reference};

/// Compare a contained reference against root-relative metadata without allocating.
pub(super) fn font_matches(scene_dir: &str, reference: &str, canonical: &Path) -> bool {
    if reference.is_empty()
        || reference.starts_with(['/', '\\'])
        || reference
            .split(['/', '\\'])
            .find(|part| !part.is_empty() && *part != ".")
            == Some("@background")
        || reference.split(['/', '\\']).any(|part| {
            let bytes = part.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        })
    {
        return false;
    }
    let mut canonical = canonical.components().rev();
    let mut parents = 0usize;
    let mut first = None;
    for part in reference
        .rsplit(['/', '\\'])
        .chain(scene_dir.rsplit(['/', '\\']))
    {
        match part {
            "" | "." => {}
            ".." => parents += 1,
            _ if parents > 0 => parents -= 1,
            _ => {
                if canonical.next().and_then(|part| part.as_os_str().to_str()) != Some(part) {
                    return false;
                }
                first = Some(part);
            }
        }
    }
    parents == 0 && canonical.next().is_none() && first != Some("@background")
}

/// Load scene-relative metadata, trying a distinct contained root path only on NotFound.
pub(super) fn resolve_font_metadata(
    root: &Path,
    base: &Path,
    reference: &str,
    source: &dyn AssetSource,
) -> Result<(PathBuf, MsdfFontMeta), BuildError> {
    let mut path = resolve_reference(root, base, reference)?;
    let text = match source.read_string(&path) {
        Ok(text) => text,
        Err(error) => {
            let fallback = if error.kind() == std::io::ErrorKind::NotFound {
                resolve_reference(root, root, reference)
                    .ok()
                    .filter(|other| *other != path)
            } else {
                None
            };
            let Some(other) = fallback else {
                return Err(BuildError::Asset(format!(
                    "could not read {}: {error}",
                    path.display()
                )));
            };
            path = other;
            source.read_string(&path).map_err(|error| {
                BuildError::Asset(format!("could not read {}: {error}", path.display()))
            })?
        }
    };
    let meta = serde_json::from_str(&text)
        .map_err(|error| BuildError::Asset(format!("{}: {error}", path.display())))?;
    Ok((path, meta))
}

impl GameApp {
    /// Count currently drawable text entities whose explicit font cannot be resolved.
    /// Hidden, empty, transparent, or invalid-scale text contributes nothing.
    pub fn missing_text_fonts(&self) -> u32 {
        let mut missing = 0u32;
        for id in self.world.ids() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            let Ok(text) = self.world.world().get::<&mp_schema::TextMsdf>(entity) else {
                continue;
            };
            if text.text.is_empty() || text.color[3] <= 0.0 || text.color[3].is_nan() {
                continue;
            }
            let Some(transform) = self.world_transform(id) else {
                continue;
            };
            if !transform.scale_x.is_finite()
                || !transform.scale_y.is_finite()
                || transform.scale_x == 0.0
                || transform.scale_y == 0.0
                || self
                    .world
                    .world()
                    .get::<&mp_schema::Visible>(entity)
                    .is_ok_and(|v| !v.0)
            {
                continue;
            }
            if self.font_asset(&text.font).is_none() {
                missing = missing.saturating_add(1);
            }
        }
        missing
    }

    /// Resolve an exact raw key, then an active scene-relative or root-relative font.
    /// Normalized aliases never select frozen background metadata.
    pub fn font_asset(&self, reference: &str) -> Option<&FontAsset> {
        self.fonts.get(reference).or_else(|| {
            [&self.font_scene_dir[..], ""].into_iter().find_map(|base| {
                self.fonts.iter().find_map(|(key, font)| {
                    (!key.starts_with("@background/")
                        && font_matches(base, reference, &font.meta_path))
                    .then_some(font)
                })
            })
        })
    }

    /// The scene's first font asset (sorted by reference) — the default UI
    /// font when a document does not name one.
    pub fn first_font(&self) -> Option<&FontAsset> {
        self.fonts
            .iter()
            .find(|(key, _)| !key.starts_with("@background/"))
            .map(|(_, font)| font)
    }

    /// Resolve the active UI font: prefers `scene.ui.theme.font` when set and
    /// loaded, falling back to [`Self::first_font`].
    pub fn ui_font_asset(&self) -> Option<&FontAsset> {
        self.scene()
            .ui
            .as_ref()
            .and_then(|doc| doc.theme.as_ref())
            .and_then(|theme| theme.font.as_deref())
            .filter(|name| !name.is_empty())
            .and_then(|name| self.font_asset(name))
            .or_else(|| self.first_font())
    }

    /// Measure text bounds `[width, height]` using the scene's first loaded font.
    pub fn measure_text(&self, text: &str, size: f32, max_width: Option<f32>) -> Option<[f32; 2]> {
        let font = self.first_font()?;
        Some(measure_text_bounds(&font.meta, text, size, max_width))
    }

    /// Measure text bounds `[width, height]` using the named loaded font reference.
    pub fn measure_text_with_font(
        &self,
        font_path: &str,
        text: &str,
        size: f32,
        max_width: Option<f32>,
    ) -> Option<[f32; 2]> {
        let font = self.font_asset(font_path)?;
        Some(measure_text_bounds(&font.meta, text, size, max_width))
    }

    /// Measure wrapped paragraph `(line_count, pixel_height)` using the active UI font.
    ///
    /// Returns `None` when no UI font is loaded or `size`, `max_width`, or `line_height`
    /// is non-finite or non-positive.
    pub fn measure_paragraph_height(
        &self,
        text: &str,
        size: f32,
        max_width: f32,
        line_height: f32,
    ) -> Option<(usize, f32)> {
        if !size.is_finite()
            || size <= 0.0
            || !max_width.is_finite()
            || max_width <= 0.0
            || !line_height.is_finite()
            || line_height <= 0.0
        {
            return None;
        }
        let font = self.ui_font_asset()?;
        let [_w, h] = measure_text_bounds(&font.meta, text, size, Some(max_width));
        let lines = ((h / size.max(1.0)).ceil() as usize).max(1);
        Some((lines, (lines as f32) * line_height))
    }

    /// Resolve `(uv_rect, texture_slot)` for an atlas frame (e.g. for textured particles).
    pub fn resolve_atlas_frame(&self, atlas: &str, frame: &str) -> Option<([f32; 4], u32)> {
        let asset = self.atlases.get(atlas)?;
        Some((frame_uv(&asset.meta, frame)?, asset.texture_slot_id))
    }
}
