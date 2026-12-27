//! Host-only PNG reading, RGBA cropping, and pixel-delta helpers.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Tightly packed RGBA8 image decoded from a PNG file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngImage {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// RGBA.
    pub rgba: Vec<u8>,
}

/// Summary of pixel differences between two equal-sized RGBA8 buffers.
#[derive(Clone, Debug, PartialEq)]
pub struct RgbaDiff {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Changed pixels.
    pub changed_pixels: u64,
    /// Changed percentage.
    pub changed_pct: f64,
    /// `[x, y, width, height]` bounding box of differing pixels, if any.
    pub dirty_bbox: Option<[u32; 4]>,
}

/// Decode a PNG file into tightly packed RGBA8 pixels.
pub fn read_png(path: impl AsRef<Path>) -> Result<PngImage, String> {
    let path = path.as_ref();
    let file =
        File::open(path).map_err(|error| format!("could not open {}: {error}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("invalid PNG {}: {error}", path.display()))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| format!("PNG {} exceeds supported buffer size", path.display()))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|error| format!("failed to decode PNG {}: {error}", path.display()))?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "unsupported PNG bit depth {:?} in {} (expected 8-bit after STRIP_16)",
            info.bit_depth,
            path.display()
        ));
    }
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|g| [g[0], g[0], g[0], g[1]])
            .collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => return Err(format!("unsupported PNG color type {other:?}")),
    };
    let expected = info.width as usize * info.height as usize * 4;
    if rgba.len() != expected {
        return Err(format!(
            "decoded PNG {} length {} does not match expected {expected}",
            path.display(),
            rgba.len()
        ));
    }
    Ok(PngImage {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// Crop an RGBA8 buffer to `[x, y, w, h]`, rejecting empty or out-of-bounds rects.
pub fn crop_rgba(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    rect: [i32; 4],
) -> Result<(u32, u32, Vec<u8>), String> {
    let expected = src_w as usize * src_h as usize * 4;
    if rgba.len() != expected {
        return Err(format!(
            "pixel buffer is {} bytes, expected {expected}",
            rgba.len()
        ));
    }
    let [x, y, w, h] = rect;
    if w <= 0 || h <= 0 {
        return Err(format!("crop rectangle {rect:?} is empty"));
    }
    let x0 = x.max(0) as i64;
    let y0 = y.max(0) as i64;
    let x1 = (x as i64 + w as i64).min(src_w as i64);
    let y1 = (y as i64 + h as i64).min(src_h as i64);
    if x1 <= x0 || y1 <= y0 {
        return Err(format!(
            "crop rectangle {rect:?} is outside {src_w}x{src_h}"
        ));
    }
    let out_w = (x1 - x0) as u32;
    let out_h = (y1 - y0) as u32;
    let mut out = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    let src_stride = src_w as usize * 4;
    let row_bytes = out_w as usize * 4;
    for row in y0..y1 {
        let start = row as usize * src_stride + x0 as usize * 4;
        out.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    Ok((out_w, out_h, out))
}

/// Compare two equal-sized RGBA8 images with per-channel tolerance `tol`.
pub fn diff_rgba(a: &PngImage, b: &PngImage, tol: u8) -> Result<RgbaDiff, String> {
    if a.width != b.width || a.height != b.height {
        return Err(format!(
            "PNG dimensions differ: {}x{} vs {}x{}",
            a.width, a.height, b.width, b.height
        ));
    }
    let mut changed = 0u64;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let total = a.width as u64 * a.height as u64;
    for y in 0..a.height {
        let row_off = (y as usize) * (a.width as usize) * 4;
        for x in 0..a.width {
            let i = row_off + (x as usize) * 4;
            let diff = a.rgba[i].abs_diff(b.rgba[i]) > tol
                || a.rgba[i + 1].abs_diff(b.rgba[i + 1]) > tol
                || a.rgba[i + 2].abs_diff(b.rgba[i + 2]) > tol
                || a.rgba[i + 3].abs_diff(b.rgba[i + 3]) > tol;
            if diff {
                changed += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let changed_pct = if total == 0 {
        0.0
    } else {
        ((changed as f64 * 100.0 / total as f64) * 10_000.0).round() / 10_000.0
    };
    let dirty_bbox = (changed > 0).then(|| [min_x, min_y, max_x - min_x + 1, max_y - min_y + 1]);
    Ok(RgbaDiff {
        width: a.width,
        height: a.height,
        changed_pixels: changed,
        changed_pct,
        dirty_bbox,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_diff_round_trip() {
        let mut rgba = vec![10u8; 4 * 4 * 4];
        rgba[(4 + 2) * 4] = 250;
        let (cw, ch, cropped) = crop_rgba(&rgba, 4, 4, [2, 1, 2, 2]).unwrap();
        assert_eq!((cw, ch), (2, 2));
        assert_eq!(cropped[0], 250);
        assert!(crop_rgba(&rgba, 4, 4, [4, 4, 2, 2]).is_err());
        assert!(crop_rgba(&rgba, 4, 4, [0, 0, 0, 2]).is_err());

        let a = PngImage {
            width: 4,
            height: 4,
            rgba: vec![10u8; 64],
        };
        let b = PngImage {
            width: 4,
            height: 4,
            rgba,
        };
        let d = diff_rgba(&a, &b, 1).unwrap();
        assert_eq!(d.changed_pixels, 1);
        assert_eq!(d.dirty_bbox, Some([2, 1, 1, 1]));
        let c = PngImage {
            width: 2,
            height: 2,
            rgba: vec![0u8; 16],
        };
        assert!(diff_rgba(&a, &c, 1).is_err());
    }

    #[test]
    fn read_png_strips_16bit_rgb_and_rgba_to_rgba8() {
        let dir = std::env::temp_dir().join(format!("mp-png16-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let rgba_path = dir.join("rgba16.png");
        {
            let file = File::create(&rgba_path).unwrap();
            let mut enc = png::Encoder::new(file, 2, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut w = enc.write_header().unwrap();
            let data: Vec<u8> = [
                0xAA00u16, 0x5500, 0x1100, 0xFF00, 0x0000, 0xCC00, 0x3300, 0x8000,
            ]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect();
            w.write_image_data(&data).unwrap();
        }
        let img = read_png(&rgba_path).unwrap();
        assert_eq!((img.width, img.height, img.rgba.len()), (2, 1, 8));
        assert_eq!(
            img.rgba,
            vec![0xAA, 0x55, 0x11, 0xFF, 0x00, 0xCC, 0x33, 0x80]
        );

        let rgb_path = dir.join("rgb16.png");
        {
            let file = File::create(&rgb_path).unwrap();
            let mut enc = png::Encoder::new(file, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut w = enc.write_header().unwrap();
            let data: Vec<u8> = [0xFF00u16, 0x8000, 0x0000, 0x1000, 0x2000, 0x3000]
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            w.write_image_data(&data).unwrap();
        }
        let img2 = read_png(&rgb_path).unwrap();
        assert_eq!((img2.width, img2.height, img2.rgba.len()), (2, 1, 8));
        assert_eq!(
            img2.rgba,
            vec![0xFF, 0x80, 0x00, 0xFF, 0x10, 0x20, 0x30, 0xFF]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
