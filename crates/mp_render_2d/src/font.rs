//! Runtime MSDF font loading from `.msdf.json` + a raw `.msdf.rgba` image.
//!
//! `mp bake font` runs `fdsm` on the host and writes an RGBA atlas where RGB
//! holds the multi-channel distance field and A is a coverage hint. Android
//! only reads the raw bytes and the glyph table; it never links a font parser.
//!
//! Glyph rectangles are stored in atlas pixels. `offset_x`/`offset_y` are the
//! top-left of the glyph relative to the pen origin at the baseline, in canvas
//! pixels (y grows down). `advance` is the horizontal advance in pixels.

use std::path::Path;

use mp_platform::{AssetSource, normalize_asset_path};
use mp_schema::TextAlign;
use mp_schema::assets::{MsdfFontMeta, MsdfGlyph};

use crate::atlas::Texture2D;
use crate::error::AssetError;
use crate::quad::QuadInstance;

/// A loaded MSDF font: metadata plus the uploaded distance-field atlas.
pub struct Font {
    /// Meta.
    pub meta: MsdfFontMeta,
    /// Texture.
    pub texture: Texture2D,
}

impl Font {
    /// Load `<path>.msdf.json` and the raw image it names.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load(
        backend: &mut impl mp_render::AsyncGpuBackend,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", path.display()))
        })?;
        let meta: MsdfFontMeta = serde_json::from_str(&text)
            .map_err(|error| AssetError::Json(format!("{}: {error}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        Self::from_meta(backend, meta, base)
    }

    /// Load a font and its raw distance field through an [`AssetSource`].
    /// No TTF/OTF parser or PNG decoder is used. Browser callers await this.
    pub async fn load_from_source_async(
        backend: &mut impl mp_render::AsyncGpuBackend,
        source: &dyn AssetSource,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        let path = path.as_ref();
        let text = source.read_string(path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", path.display()))
        })?;
        let meta: MsdfFontMeta = serde_json::from_str(&text)
            .map_err(|error| AssetError::Json(format!("{}: {error}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let image_path = normalize_asset_path(base, &meta.image);
        let bytes = source.read_bytes(&image_path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", image_path.display()))
        })?;
        Self::from_raw_async(backend, meta, &bytes).await
    }

    /// Load a font and its raw distance field through an [`AssetSource`].
    /// No TTF/OTF parser or PNG decoder is used.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load_from_source(
        backend: &mut impl mp_render::AsyncGpuBackend,
        source: &dyn AssetSource,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::load_from_source_async(backend, source, path))
    }

    /// Build a font from parsed metadata and a directory containing the raw
    /// `.msdf.rgba` image.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_meta(
        backend: &mut impl mp_render::AsyncGpuBackend,
        meta: MsdfFontMeta,
        base: &Path,
    ) -> Result<Self, AssetError> {
        let image_path = base.join(&meta.image);
        let bytes = std::fs::read(&image_path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", image_path.display()))
        })?;
        Self::from_raw(backend, meta, &bytes)
    }

    /// Build a font from metadata plus in-memory raw RGBA8 bytes.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_raw(
        backend: &mut impl mp_render::AsyncGpuBackend,
        meta: MsdfFontMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::from_raw_async(backend, meta, bytes))
    }

    /// Build a font from decoded metadata and in-memory MSDF pixels.
    pub async fn from_raw_async(
        backend: &mut impl mp_render::AsyncGpuBackend,
        meta: MsdfFontMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        // MSDF data is not colour: keep it in a linear (non-sRGB) texture so
        // the distance values round-trip exactly.
        let texture = Texture2D::from_rgba8_async(
            backend,
            meta.width,
            meta.height,
            bytes,
            false,
            "mp-msdf-font",
        )
        .await?;
        Ok(Self { meta, texture })
    }

    /// Glyph.
    pub fn glyph(&self, ch: char) -> Option<&MsdfGlyph> {
        glyph_for(&self.meta, ch)
    }

    /// Lay out `text` into MSDF quads using this font's baked metrics.
    #[allow(clippy::too_many_arguments)]
    pub fn layout(
        &self,
        atlas_id: u32,
        text: &str,
        origin: [f32; 2],
        size_px: f32,
        color: [f32; 4],
        z_layer: f32,
        max_width: Option<f32>,
        align: TextAlign,
    ) -> Vec<QuadInstance> {
        layout_text(
            &self.meta, atlas_id, text, origin, size_px, color, z_layer, max_width, align,
        )
    }

    /// Measured `[width, height]` of the same layout.
    pub fn measure(&self, text: &str, size_px: f32, max_width: Option<f32>) -> [f32; 2] {
        measure_text(&self.meta, text, size_px, max_width)
    }
}

/// Normalized `[u0, v0, u1, v1]` for a glyph using exact frame edges, matching
/// [`crate::atlas::frame_uv`].
pub fn glyph_uv(meta: &MsdfFontMeta, glyph: &MsdfGlyph) -> [f32; 4] {
    let width = meta.width.max(1) as f32;
    let height = meta.height.max(1) as f32;
    [
        glyph.x as f32 / width,
        glyph.y as f32 / height,
        (glyph.x as f32 + glyph.w as f32) / width,
        (glyph.y as f32 + glyph.h as f32) / height,
    ]
}

/// Find a glyph without allocating a temporary UTF-8 `String`.
pub fn glyph_for(meta: &MsdfFontMeta, ch: char) -> Option<&MsdfGlyph> {
    let mut utf8 = [0u8; 4];
    meta.glyphs.get(ch.encode_utf8(&mut utf8))
}

/// Lay out text without touching the GPU.
#[allow(clippy::too_many_arguments)]
pub fn layout_text(
    meta: &MsdfFontMeta,
    atlas_id: u32,
    text: &str,
    origin: [f32; 2],
    size_px: f32,
    color: [f32; 4],
    z_layer: f32,
    max_width: Option<f32>,
    align: TextAlign,
) -> Vec<QuadInstance> {
    let mut quads = Vec::new();
    layout_text_into(
        meta, atlas_id, text, origin, size_px, color, z_layer, max_width, align, &mut quads,
    );
    quads
}

/// Shift the quads emitted for one line horizontally around `origin[0]`.
///
/// The layout is always built left-to-right, so alignment is a single pass over
/// the line's slice of the output vector. This keeps the hot path allocation
/// free: no temporary line buffer or measured string is created.
fn align_line(out: &mut [QuadInstance], line_start: usize, line_width: f32, align: TextAlign) {
    let shift = match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => -line_width * 0.5,
        TextAlign::Right => -line_width,
    };
    if shift == 0.0 {
        return;
    }
    for quad in &mut out[line_start..] {
        quad.model_matrix[12] += shift;
    }
}

/// Append laid-out glyphs to a caller-owned vector without clearing it.
///
/// With sufficient reserved capacity this performs no heap allocation, making
/// it suitable for the per-frame quad-emission path. `align` shifts every
/// laid-out line around `origin[0]`; text without `align` remains left-anchored.
#[allow(clippy::too_many_arguments)]
pub fn layout_text_into(
    meta: &MsdfFontMeta,
    atlas_id: u32,
    text: &str,
    origin: [f32; 2],
    size_px: f32,
    color: [f32; 4],
    z_layer: f32,
    max_width: Option<f32>,
    align: TextAlign,
    out: &mut Vec<QuadInstance>,
) {
    let scale = size_px.max(0.0001) / meta.size.max(0.0001);
    let mut state = (out, 0usize);
    state.1 = state.0.len();

    crate::font_wrap::walk_wrapped(
        meta,
        text,
        origin,
        size_px,
        max_width,
        &mut state,
        |(out, _), ch, pen_x, pen_y, _adv| {
            if let Some(glyph) = glyph_for(meta, ch)
                && glyph.w > 0
                && glyph.h > 0
            {
                let width = glyph.w as f32 * scale;
                let height = glyph.h as f32 * scale;
                let center = [
                    pen_x + (glyph.offset_x + glyph.w as f32 * 0.5) * scale,
                    pen_y + (glyph.offset_y + glyph.h as f32 * 0.5) * scale,
                ];
                out.push(QuadInstance::msdf(
                    center,
                    [width, height],
                    0.0,
                    glyph_uv(meta, glyph),
                    color,
                    atlas_id,
                    meta.px_range,
                    z_layer,
                ));
            }
        },
        |(out, line_start), line_width| {
            align_line(out, *line_start, line_width, align);
            *line_start = out.len();
        },
    );
}

/// Measure text bounds `[width, height]` using the exact word-aware wrapping
/// rules of [`layout_text_into`]. Performs zero heap allocations.
pub fn measure_text_bounds(
    meta: &MsdfFontMeta,
    text: &str,
    size_px: f32,
    max_width: Option<f32>,
) -> [f32; 2] {
    crate::font_wrap::walk_wrapped(
        meta,
        text,
        [0.0, 0.0],
        size_px,
        max_width,
        &mut (),
        |_, _, _, _, _| {},
        |_, _| {},
    )
}

/// Measure text using the same wrapping rules as [`layout_text`].
pub fn measure_text(
    meta: &MsdfFontMeta,
    text: &str,
    size_px: f32,
    max_width: Option<f32>,
) -> [f32; 2] {
    measure_text_bounds(meta, text, size_px, max_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn meta() -> MsdfFontMeta {
        let mut glyphs = BTreeMap::new();
        glyphs.insert(
            "A".to_owned(),
            MsdfGlyph {
                x: 0,
                y: 0,
                w: 20,
                h: 30,
                advance: 22.0,
                offset_x: 0.0,
                offset_y: -25.0,
            },
        );
        glyphs.insert(
            "B".to_owned(),
            MsdfGlyph {
                x: 20,
                y: 0,
                w: 20,
                h: 30,
                advance: 22.0,
                offset_x: 0.0,
                offset_y: -25.0,
            },
        );
        glyphs.insert(
            " ".to_owned(),
            MsdfGlyph {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                advance: 12.0,
                offset_x: 0.0,
                offset_y: 0.0,
            },
        );
        MsdfFontMeta {
            version: 1,
            image: "font.msdf.rgba".to_owned(),
            width: 40,
            height: 30,
            size: 40.0,
            px_range: 4.0,
            line_height: 48.0,
            glyphs,
        }
    }

    #[test]
    fn layout_produces_one_quad_per_visible_glyph() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            3,
            "A B",
            [10.0, 100.0],
            40.0,
            [1.0; 4],
            2.0,
            None,
            TextAlign::Left,
        );
        assert_eq!(quads.len(), 2);
        assert!(quads.iter().all(|quad| quad.atlas_id() == 3));
        assert!(
            quads
                .iter()
                .all(|quad| quad.mode() == crate::quad::QUAD_MODE_MSDF)
        );
        assert!(quads.iter().all(|quad| quad.z_layer() == 2.0));
        // A starts at x=10; space advances 12; B starts at x=44.
        assert!((quads[1].model_matrix[12] - (44.0 + 10.0)).abs() < 1e-4);
    }

    #[test]
    fn glyph_uv_is_normalized() {
        let meta = meta();
        let uv = glyph_uv(&meta, meta.glyphs.get("B").unwrap());
        assert!((uv[0] - 0.5).abs() < 1e-6);
        assert!((uv[2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn measure_wraps_at_max_width() {
        let meta = meta();
        let measured = measure_text(&meta, "AB AB", 40.0, Some(50.0));
        assert!(measured[1] > 48.0, "wrapping should produce two lines");
    }

    #[test]
    fn newline_resets_the_pen() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            0,
            "A\nB",
            [0.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Left,
        );
        assert_eq!(quads.len(), 2);
        assert!((quads[1].model_matrix[12] - 10.0).abs() < 1e-4);
        assert!(quads[1].model_matrix[13] > quads[0].model_matrix[13]);
    }

    fn centers(quads: &[QuadInstance]) -> Vec<f32> {
        quads.iter().map(|quad| quad.model_matrix[12]).collect()
    }

    #[test]
    fn left_alignment_preserves_existing_positions() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            0,
            "AB",
            [100.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Left,
        );
        let centers = centers(&quads);
        assert!((centers[0] - 110.0).abs() < 1e-4);
        assert!((centers[1] - 132.0).abs() < 1e-4);
    }

    #[test]
    fn center_alignment_centers_each_line() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            0,
            "AB",
            [100.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Center,
        );
        let centers = centers(&quads);
        assert!((centers[0] - 88.0).abs() < 1e-4);
        assert!((centers[1] - 110.0).abs() < 1e-4);
    }

    #[test]
    fn right_alignment_ends_at_origin() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            0,
            "AB",
            [100.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Right,
        );
        let centers = centers(&quads);
        // Line width is 44, so the first glyph center lands at 100 - 44 + 10.
        assert!((centers[0] - 66.0).abs() < 1e-4);
        assert!((centers[1] - 88.0).abs() < 1e-4);
    }

    #[test]
    fn alignment_with_newlines_centers_each_line() {
        let meta = meta();
        let quads = layout_text(
            &meta,
            0,
            "A\nB",
            [100.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Center,
        );
        assert_eq!(quads.len(), 2);
        // Each line contains one 22 px advance, so both centers shift by 11.
        assert!((quads[0].model_matrix[12] - 99.0).abs() < 1e-4);
        assert!((quads[1].model_matrix[12] - 99.0).abs() < 1e-4);
        assert!(quads[1].model_matrix[13] > quads[0].model_matrix[13]);
    }

    #[test]
    fn measure_text_uses_glyph_table() {
        let meta = meta();
        // "AB" advances 22 + 22; a missing glyph would use the 10 px fallback.
        let measured = measure_text(&meta, "AB", 40.0, None);
        assert!((measured[0] - 44.0).abs() < 1e-4);
    }

    #[test]
    fn word_wrapping_keeps_uppercase_tokens_intact() {
        let mut meta = meta();
        for ch in ['P', 'A', 'N', 'T', 'R', 'Y', 'C'] {
            meta.glyphs.insert(
                ch.to_string(),
                MsdfGlyph {
                    x: 0,
                    y: 0,
                    w: 10,
                    h: 20,
                    advance: 10.0,
                    offset_x: 0.0,
                    offset_y: -20.0,
                },
            );
        }
        // "PANTRY" = 60px, " " = 12px, "CAP" = 30px (total 102px).
        // At max_width = 90px, old char-wrap emitted "PANTRY CA" / "P".
        let quads = layout_text(
            &meta,
            0,
            "PANTRY CAP",
            [0.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            Some(90.0),
            TextAlign::Left,
        );
        assert_eq!(quads.len(), 9);
        let y0 = quads[0].model_matrix[13];
        let line1: usize = quads
            .iter()
            .filter(|q| (q.model_matrix[13] - y0).abs() < 1e-4)
            .count();
        let line2: usize = quads
            .iter()
            .filter(|q| (q.model_matrix[13] - (y0 + 48.0)).abs() < 1e-4)
            .count();
        assert_eq!(line1, 6, "first line must hold PANTRY");
        assert_eq!(line2, 3, "second line must hold CAP");
        let bounds = measure_text_bounds(&meta, "PANTRY CAP", 40.0, Some(90.0));
        assert!((bounds[0] - 60.0).abs() < 1e-4);
        assert!((bounds[1] - 96.0).abs() < 1e-4);
    }

    #[test]
    fn word_wrapping_falls_back_to_char_break_for_long_token_and_handles_crlf() {
        let meta = meta();
        // Single unbroken token "ABAB" (88px) exceeds max_width (50px) -> 2 lines of 2 glyphs.
        let bounds = measure_text_bounds(&meta, "ABAB", 40.0, Some(50.0));
        assert!((bounds[0] - 44.0).abs() < 1e-4);
        assert!((bounds[1] - 96.0).abs() < 1e-4);
        // CRLF, CR, and LF all produce clean line breaks without fallback glyphs.
        let crlf = layout_text(
            &meta,
            0,
            "A\r\nB\rA",
            [0.0, 0.0],
            40.0,
            [1.0; 4],
            0.0,
            None,
            TextAlign::Left,
        );
        assert_eq!(crlf.len(), 3);
        assert!((crlf[1].model_matrix[13] - (crlf[0].model_matrix[13] + 48.0)).abs() < 1e-4);
        assert!((crlf[2].model_matrix[13] - (crlf[0].model_matrix[13] + 96.0)).abs() < 1e-4);
    }
}
