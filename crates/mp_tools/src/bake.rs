//! Host-only asset bakers: PNG atlases and MSDF fonts.
//!
//! These run in `mp` on the developer machine. Android never decodes PNG or
//! parses a font: the runtime only loads the raw `.rgba` bytes and the JSON
//! metadata written here.
//!
//! The font path is pure Rust (`fdsm` + `fdsm-ttf-parser`), so no external
//! `msdfgen` binary is required.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fdsm::bezier::scanline::FillRule;
use fdsm::generate::generate_msdf;
use fdsm::render::correct_sign_msdf;
use fdsm::shape::Shape;
use fdsm::transform::Transform;
use fdsm_ttf_parser::ttf_parser::{Face, GlyphId, Rect};
use image::RgbImage;
use mp_schema::assets::{AtlasFrame, AtlasMeta, MsdfFontMeta, MsdfGlyph};

/// Options for [`bake_font`].
#[derive(Clone, Debug)]
pub struct FontBakeOptions {
    /// Em size in pixels.
    pub size: f32,
    /// Distance-field range in pixels.
    pub px_range: f32,
    /// Characters to bake, in atlas order.
    pub charset: Vec<char>,
}

impl Default for FontBakeOptions {
    fn default() -> Self {
        Self {
            size: 48.0,
            px_range: 4.0,
            charset: ascii_charset(),
        }
    }
}

/// Printable ASCII 32..=126.
pub fn ascii_charset() -> Vec<char> {
    (32u8..=126).map(char::from).collect()
}

/// Options for [`bake_atlas`] and `bake_atlas_directory`.
#[derive(Clone, Debug)]
pub struct AtlasBakeOptions {
    /// Optional explicit frames. Defaults to a single `full` frame.
    pub frames: BTreeMap<String, AtlasFrame>,
    /// Transparent ring outside the bleed, in pixels.
    pub padding: u32,
    /// Edge-pixel bleed, in pixels.
    pub extrude: u32,
    /// Largest atlas side, in pixels.
    pub max_size: u32,
    /// Keep the atlas dimensions powers of two.
    pub pot: bool,
    /// Trim fully transparent borders from each sprite.
    pub trim: bool,
    /// Texture sampling filter written into `.atlas.json`.
    pub filter: mp_schema::assets::AtlasFilter,
    /// Nearest-neighbor integer pixel scale factor (`1..=8`).
    pub scale: u32,
    /// Optional path to write a human-viewable PNG preview of the packed sheet.
    pub preview_png: Option<PathBuf>,
}

impl Default for AtlasBakeOptions {
    fn default() -> Self {
        Self {
            frames: BTreeMap::new(),
            padding: 2,
            extrude: 1,
            max_size: 2048,
            pot: false,
            trim: true,
            filter: mp_schema::assets::AtlasFilter::Linear,
            scale: 1,
            preview_png: None,
        }
    }
}

/// What a bake produced.
#[derive(Clone, Debug, Default)]
pub struct BakeReport {
    /// Files.
    pub files: Vec<PathBuf>,
    /// Metadata JSON and runtime RGBA outputs, independent of `files` order.
    pub json_path: Option<PathBuf>,
    /// RGBA path.
    pub rgba_path: Option<PathBuf>,
    /// Requested chars.
    pub requested_chars: usize,
    /// Glyphs.
    pub glyphs: usize,
    /// No ink.
    pub no_ink: Vec<char>,
    /// Missing.
    pub missing: Vec<char>,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Frames written by a directory atlas bake.
    pub frame_count: usize,
    /// Packed sprite area divided by atlas area.
    pub occupancy: f32,
    /// Sprites whose transparent border was trimmed.
    pub trimmed: usize,
    /// Padding ring used for this bake.
    pub padding: u32,
}

/// Bake a TTF/OTF into `.msdf.rgba`, `.msdf.json` and a host-only `.msdf.png`.
///
/// `out_prefix` is a path without extension, e.g. `assets/font`.
pub fn bake_font(
    input: impl AsRef<Path>,
    out_prefix: impl AsRef<Path>,
    options: &FontBakeOptions,
) -> Result<BakeReport, String> {
    let input = input.as_ref();
    let out_prefix = out_prefix.as_ref();
    if !(options.size > 0.0 && options.size <= 4096.0) {
        return Err(format!("font size {} is outside 0..=4096", options.size));
    }
    if !(options.px_range >= 0.5 && options.px_range <= 64.0) {
        return Err(format!("px_range {} is outside 0.5..=64", options.px_range));
    }

    let bytes = std::fs::read(input)
        .map_err(|error| format!("could not read {}: {error}", input.display()))?;
    let face = Face::parse(&bytes, 0)
        .map_err(|error| format!("could not parse {}: {error}", input.display()))?;
    crate::font_gate::check_font_source(input, &face, &options.charset)?;

    let units_per_em = face.units_per_em() as f64;
    if units_per_em <= 0.0 {
        return Err("font reports zero units per em".to_owned());
    }
    let scale = options.size as f64 / units_per_em;
    let px_range = options.px_range as f64;

    struct Pending {
        ch: char,
        advance: f32,
        offset_x: f32,
        offset_y: f32,
        image: Option<RgbImage>,
    }

    let mut pending = Vec::with_capacity(options.charset.len());
    let mut missing = Vec::new();
    let mut no_ink = Vec::new();

    for &ch in &options.charset {
        let Some(glyph_id) = face.glyph_index(ch) else {
            missing.push(ch);
            continue;
        };
        let advance = face.glyph_hor_advance(glyph_id).unwrap_or(0) as f64 * scale;
        let (image, bbox) = match rasterize_glyph(&face, glyph_id, scale, px_range) {
            GlyphRaster::Image { image, bbox } => (image, bbox),
            GlyphRaster::NoInk => {
                no_ink.push(ch);
                pending.push(Pending {
                    ch,
                    advance: advance as f32,
                    offset_x: 0.0,
                    offset_y: 0.0,
                    image: None,
                });
                continue;
            }
            GlyphRaster::Failed => {
                missing.push(ch);
                continue;
            }
        };

        let offset_x = bbox.x_min as f64 * scale - px_range;
        let offset_y = -(bbox.y_max as f64) * scale - px_range;

        pending.push(Pending {
            ch,
            advance: advance as f32,
            offset_x: offset_x as f32,
            offset_y: offset_y as f32,
            image: Some(image),
        });
    }

    let cell_width = pending
        .iter()
        .filter_map(|p| p.image.as_ref().map(|image| image.width()))
        .max()
        .unwrap_or(1);
    let cell_height = pending
        .iter()
        .filter_map(|p| p.image.as_ref().map(|image| image.height()))
        .max()
        .unwrap_or(1);
    let drawable = pending.iter().filter(|p| p.image.is_some()).count();
    if drawable == 0 {
        return Err("font produced no drawable glyphs".to_owned());
    }

    let columns = (drawable as f64).sqrt().ceil() as u32;
    let columns = columns.max(1);
    let rows = (drawable as u32).div_ceil(columns).max(1);
    let width = columns * cell_width.max(1);
    let height = rows * cell_height.max(1);
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(format!(
            "MSDF atlas {width}x{height} is outside 1..=16384; lower --size or the charset"
        ));
    }

    let mut atlas = RgbImage::new(width, height);
    let mut glyphs = BTreeMap::new();
    let mut index = 0u32;

    for entry in pending {
        let (x, y, w, h) = if let Some(image) = &entry.image {
            let column = index % columns;
            let row = index / columns;
            index += 1;
            let x = column * cell_width;
            let y = row * cell_height;
            for (gx, gy, pixel) in image.enumerate_pixels() {
                atlas.put_pixel(x + gx, y + gy, *pixel);
            }
            (x, y, image.width(), image.height())
        } else {
            (0, 0, 0, 0)
        };

        glyphs.insert(
            entry.ch.to_string(),
            MsdfGlyph {
                x,
                y,
                w,
                h,
                advance: entry.advance,
                offset_x: entry.offset_x,
                offset_y: entry.offset_y,
            },
        );
    }

    let rgba = rgb_to_rgba(&atlas);
    let line_height =
        (face.ascender() as f64 - face.descender() as f64 + face.line_gap() as f64) * scale;

    let (json_path, raw_path, png_path) = output_paths(out_prefix, "msdf");
    write_parent(&raw_path)?;
    std::fs::write(&raw_path, &rgba)
        .map_err(|error| format!("could not write {}: {error}", raw_path.display()))?;
    image::save_buffer(&png_path, &rgba, width, height, image::ColorType::Rgba8)
        .map_err(|error| format!("could not write {}: {error}", png_path.display()))?;

    let meta = MsdfFontMeta {
        version: 1,
        image: raw_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("font.msdf.rgba")
            .to_owned(),
        width,
        height,
        size: options.size,
        px_range: options.px_range,
        line_height: line_height as f32,
        glyphs,
    };
    write_json(&json_path, &meta)?;

    no_ink.sort();
    no_ink.dedup();
    missing.sort();
    missing.dedup();

    Ok(BakeReport {
        json_path: Some(json_path.clone()),
        rgba_path: Some(raw_path.clone()),
        files: vec![raw_path, json_path, png_path],
        requested_chars: options.charset.len(),
        glyphs: drawable,
        no_ink,
        missing,
        width,
        height,
        ..BakeReport::default()
    })
}

enum GlyphRaster {
    Image { image: RgbImage, bbox: Rect },
    NoInk,
    Failed,
}

fn rasterize_glyph(face: &Face<'_>, glyph_id: GlyphId, scale: f64, px_range: f64) -> GlyphRaster {
    let Some(bbox) = face.glyph_bounding_box(glyph_id) else {
        return GlyphRaster::NoInk;
    };
    let ink_width = ((bbox.x_max as f64 - bbox.x_min as f64) * scale).max(0.0);
    let ink_height = ((bbox.y_max as f64 - bbox.y_min as f64) * scale).max(0.0);
    if ink_width < 0.01 || ink_height < 0.01 {
        return GlyphRaster::NoInk;
    }

    let margin_f = px_range.ceil();
    let width_f = ink_width.ceil();
    let height_f = ink_height.ceil();
    if !margin_f.is_finite() || margin_f < 0.0 || !width_f.is_finite() || !height_f.is_finite() {
        return GlyphRaster::Failed;
    }
    let margin = (margin_f as u64).saturating_mul(2);
    let Some(width) = (width_f as u64).checked_add(margin) else {
        return GlyphRaster::Failed;
    };
    let Some(height) = (height_f as u64).checked_add(margin) else {
        return GlyphRaster::Failed;
    };
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return GlyphRaster::Failed;
    }
    let (width, height) = (width as u32, height as u32);

    let Some(mut shape) = fdsm_ttf_parser::load_shape_from_face(face, glyph_id) else {
        return GlyphRaster::Failed;
    };

    // Map font units into the local image. Fonts use y-up, so the generated
    // image is flipped vertically afterwards.
    let translation = nalgebra::Vector2::new(
        px_range - bbox.x_min as f64 * scale,
        px_range - bbox.y_min as f64 * scale,
    );
    let similarity = nalgebra::Similarity2::new(translation, 0.0, scale);
    let affine: nalgebra::Affine2<f64> = nalgebra::convert(similarity);

    shape.transform(&affine);
    let colored = Shape::edge_coloring_simple(shape, 0.03, 0x5EED_1234);
    let prepared = colored.prepare();

    let mut image = RgbImage::new(width, height);
    generate_msdf(&prepared, px_range, &mut image);
    correct_sign_msdf(&mut image, &prepared, FillRule::Nonzero);

    // Flip vertically: font space is y-up, texture space is y-down.
    let mut flipped = RgbImage::new(width, height);
    for (x, y, pixel) in image.enumerate_pixels() {
        flipped.put_pixel(x, height - 1 - y, *pixel);
    }
    GlyphRaster::Image {
        image: flipped,
        bbox,
    }
}

/// Bake a PNG into a raw `.rgba` plus `.atlas.json`.
///
/// `out_prefix` is a path without extension, e.g. `assets/ui`.
pub fn bake_atlas(
    input: impl AsRef<Path>,
    out_prefix: impl AsRef<Path>,
    options: &AtlasBakeOptions,
) -> Result<BakeReport, String> {
    let input = input.as_ref();
    let out_prefix = out_prefix.as_ref();

    let image = image::open(input)
        .map_err(|error| format!("could not decode {}: {error}", input.display()))?
        .into_rgba8();
    let (width, height, raw_rgba) = scale_rgba_nearest(
        image.width(),
        image.height(),
        image.into_raw(),
        options.scale,
    )?;
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(format!("atlas {width}x{height} is outside 1..=16384"));
    }

    let mut frames = options.frames.clone();
    if frames.is_empty() {
        frames.insert("full".to_owned(), AtlasFrame::new(0, 0, width, height));
    }
    validate_frames(&frames, width, height)?;

    let (json_path, raw_path, _png_path) = output_paths(out_prefix, "atlas");
    write_parent(&raw_path)?;
    std::fs::write(&raw_path, &raw_rgba)
        .map_err(|error| format!("could not write {}: {error}", raw_path.display()))?;
    if let Some(preview_path) = options.preview_png.as_ref() {
        write_parent(preview_path)?;
        crate::write_png(preview_path, width, height, &raw_rgba)
            .map_err(|error| format!("could not write {}: {error}", preview_path.display()))?;
    }

    let meta = AtlasMeta {
        version: 1,
        image: raw_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("atlas.rgba")
            .to_owned(),
        width,
        height,
        filter: options.filter,
        frames,
    };
    write_json(&json_path, &meta)?;

    Ok(BakeReport {
        json_path: Some(json_path.clone()),
        rgba_path: Some(raw_path.clone()),
        files: vec![raw_path, json_path],
        glyphs: 0,
        missing: Vec::new(),
        width,
        height,
        ..BakeReport::default()
    })
}

/// Exact nearest-neighbor integer upscale for RGBA8 buffers (`scale` in `1..=8`).
pub(crate) fn scale_rgba_nearest(
    width: u32,
    height: u32,
    raw: Vec<u8>,
    scale: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if !(1..=8).contains(&scale) {
        return Err(format!("--scale {scale} is outside 1..=8"));
    }
    if scale == 1 {
        return Ok((width, height, raw));
    }
    let out_w = width
        .checked_mul(scale)
        .ok_or_else(|| "scaled atlas width overflows u32".to_owned())?;
    let out_h = height
        .checked_mul(scale)
        .ok_or_else(|| "scaled atlas height overflows u32".to_owned())?;
    let mut out = vec![0u8; out_w as usize * out_h as usize * 4];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let src = (y * width as usize + x) * 4;
            let px = &raw[src..src + 4];
            for dy in 0..scale as usize {
                let oy = y * scale as usize + dy;
                for dx in 0..scale as usize {
                    let ox = x * scale as usize + dx;
                    let dst = (oy * out_w as usize + ox) * 4;
                    out[dst..dst + 4].copy_from_slice(px);
                }
            }
        }
    }
    Ok((out_w, out_h, out))
}

/// Every frame must be non-empty and inside the atlas.
fn validate_frames(
    frames: &BTreeMap<String, AtlasFrame>,
    width: u32,
    height: u32,
) -> Result<(), String> {
    for (name, frame) in frames {
        if frame.w == 0 || frame.h == 0 {
            return Err(format!("frame `{name}` has zero size"));
        }
        if frame.x.checked_add(frame.w).is_none_or(|end| end > width)
            || frame.y.checked_add(frame.h).is_none_or(|end| end > height)
        {
            return Err(format!(
                "frame `{name}` {}x{} at ({}, {}) exceeds {width}x{height}",
                frame.w, frame.h, frame.x, frame.y
            ));
        }
    }
    Ok(())
}

pub(crate) fn output_paths(prefix: &Path, kind: &str) -> (PathBuf, PathBuf, PathBuf) {
    let raw_str = prefix.to_string_lossy();
    let json_suffix = format!(".{kind}.json");
    let rgba_suffix = format!(".{kind}.rgba");
    let png_suffix = format!(".{kind}.png");
    let stem = raw_str
        .strip_suffix(&json_suffix)
        .or_else(|| raw_str.strip_suffix(&rgba_suffix))
        .or_else(|| raw_str.strip_suffix(&png_suffix))
        .unwrap_or(&raw_str);
    let json = PathBuf::from(format!("{stem}.{kind}.json"));
    let raw = PathBuf::from(format!("{stem}.{kind}.rgba"));
    let png = PathBuf::from(format!("{stem}.{kind}.png"));
    (json, raw, png)
}

pub(crate) fn write_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    Ok(())
}

pub(crate) fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    write_parent(path)?;
    let json = serde_json::to_string_pretty(value)
        .map_err(|error| format!("could not encode {}: {error}", path.display()))?;
    std::fs::write(path, format!("{json}\n"))
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn rgb_to_rgba(image: &RgbImage) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(image.width() as usize * image.height() as usize * 4);
    for pixel in image.pixels() {
        rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_paths_dedupes_matching_suffixes() {
        let (json, raw, png) = output_paths(Path::new("assets/textures/hero.atlas.json"), "atlas");
        assert_eq!(json, PathBuf::from("assets/textures/hero.atlas.json"));
        assert_eq!(raw, PathBuf::from("assets/textures/hero.atlas.rgba"));
        assert_eq!(png, PathBuf::from("assets/textures/hero.atlas.png"));

        let (json, raw, _) = output_paths(Path::new("assets/textures/hero"), "atlas");
        assert_eq!(json, PathBuf::from("assets/textures/hero.atlas.json"));
        assert_eq!(raw, PathBuf::from("assets/textures/hero.atlas.rgba"));

        let (json, raw, _) = output_paths(Path::new("assets/fonts/ui.msdf.rgba"), "msdf");
        assert_eq!(json, PathBuf::from("assets/fonts/ui.msdf.json"));
        assert_eq!(raw, PathBuf::from("assets/fonts/ui.msdf.rgba"));
    }

    #[test]
    fn ascii_charset_is_printable() {
        let charset = ascii_charset();
        assert_eq!(charset.len(), 95);
        assert_eq!(charset[0], ' ');
        assert_eq!(*charset.last().unwrap(), '~');
    }

    #[test]
    fn atlas_frame_coordinates_cannot_wrap() {
        for frame in [
            AtlasFrame::new(u32::MAX - 5, 0, 10, 1),
            AtlasFrame::new(0, u32::MAX - 5, 1, 10),
        ] {
            let frames = BTreeMap::from([("overflow".to_owned(), frame)]);
            assert!(
                validate_frames(&frames, 16, 16)
                    .unwrap_err()
                    .contains("exceeds")
            );
        }
    }

    #[test]
    fn atlas_bake_round_trips_a_tiny_png() {
        let dir = std::env::temp_dir().join("mp-bake-atlas-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("ui.png");
        let rgba = vec![255u8; 4 * 2 * 2];
        image::save_buffer(&png, &rgba, 2, 2, image::ColorType::Rgba8).unwrap();

        let prefix = dir.join("ui");
        let report = bake_atlas(&png, &prefix, &AtlasBakeOptions::default()).unwrap();
        assert_eq!(report.width, 2);
        assert_eq!(report.height, 2);
        assert!(dir.join("ui.atlas.json").exists());
        assert_eq!(std::fs::read(dir.join("ui.atlas.rgba")).unwrap().len(), 16);

        let text = std::fs::read_to_string(dir.join("ui.atlas.json")).unwrap();
        let meta: AtlasMeta = serde_json::from_str(&text).unwrap();
        assert!(meta.frames.contains_key("full"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rasterize_glyph_separates_no_ink_from_oversized_failure() {
        let font_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
        let bytes = std::fs::read(&font_path).unwrap();
        let face = Face::parse(&bytes, 0).unwrap();
        let scale = 16.0_f64 / face.units_per_em() as f64;

        let space_id = face.glyph_index(' ').unwrap();
        assert!(matches!(
            rasterize_glyph(&face, space_id, scale, 2.0),
            GlyphRaster::NoInk
        ));

        let a_id = face.glyph_index('A').unwrap();
        assert!(matches!(
            rasterize_glyph(&face, a_id, scale, 2.0),
            GlyphRaster::Image { .. }
        ));

        let huge_scale = 8192.0_f64 / face.units_per_em() as f64;
        let m_id = face.glyph_index('M').unwrap();
        assert!(matches!(
            rasterize_glyph(&face, m_id, huge_scale, 64.0),
            GlyphRaster::Failed
        ));
    }

    #[test]
    fn bake_font_keeps_space_out_of_missing_and_records_unbaked_glyphs() {
        let font_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
        let dir = std::env::temp_dir().join(format!("mp-bake-font-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let prefix = dir.join("small");
        let report = bake_font(
            &font_path,
            &prefix,
            &FontBakeOptions {
                size: 16.0,
                px_range: 2.0,
                charset: vec![' ', 'A', '\u{10ffff}'],
            },
        )
        .unwrap();
        assert_eq!(report.missing, vec!['\u{10ffff}']);
        let meta: MsdfFontMeta = serde_json::from_str(
            &std::fs::read_to_string(prefix.with_extension("msdf.json")).unwrap(),
        )
        .unwrap();
        assert!(meta.glyphs.contains_key(" "));
        assert_eq!(meta.glyphs[" "].w, 0);
        assert!(meta.glyphs["A"].w > 0);
        assert!(!meta.glyphs.contains_key("\u{10ffff}"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
