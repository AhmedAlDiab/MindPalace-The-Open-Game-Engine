//! Font and atlas lookup helpers plus text measurement on [`GameApp`].

use mp_render_2d::{frame_uv, measure_text_bounds};

use crate::{FontAsset, GameApp};

impl GameApp {
    /// MSDF font asset by its scene reference (e.g. `fonts/ui.msdf.json`).
    pub fn font_asset(&self, reference: &str) -> Option<&FontAsset> {
        self.fonts.get(reference)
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
