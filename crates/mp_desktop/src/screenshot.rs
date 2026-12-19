//! Desktop screenshot capture helpers and zero-dependency PNG encoder.
//!
//! `mp_cli` and `mp_runner` may pass `mp_tools::write_png` via
//! `PreviewOptions::screenshot_writer`; when unset, [`encode_png_rgba`] writes
//! a valid, uncompressed (stored-DEFLATE) PNG with zero extra crate deps.

use std::path::{Path, PathBuf};

/// Function signature for optional external PNG writers.
pub type PngWriter = fn(&Path, u32, u32, &[u8]) -> Result<(), String>;

/// Sanitize a screenshot label for safe filenames (`[A-Za-z0-9_-]`).
pub fn sanitize_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len().min(64));
    for ch in label.chars().take(64) {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "capture".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Destination path under `screenshots/<label>_<tick>.png`.
pub fn output_path(label: &str, tick: u64) -> PathBuf {
    PathBuf::from("screenshots").join(format!("{}_{}.png", sanitize_label(label), tick))
}

/// Save RGBA8 bytes as a PNG using `writer` if supplied, else [`encode_png_rgba`].
pub fn save_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    writer: Option<PngWriter>,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("create dir failed: {e}"))?;
    }
    if let Some(write_fn) = writer {
        return write_fn(path, width, height, rgba);
    }
    let bytes = encode_png_rgba(width, height, rgba)?;
    std::fs::write(path, bytes).map_err(|e| format!("write png failed: {e}"))
}

/// Encode tightly packed RGBA8 pixels into a valid PNG using stored DEFLATE blocks.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or("image row size overflow")?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or("image size overflow")?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(format!(
            "invalid RGBA buffer: got {} bytes for {width}x{height}",
            rgba.len()
        ));
    }
    // Prepend filter byte 0 (None) to each scanline.
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for row in 0..height as usize {
        raw.push(0);
        let start = row * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let zlib = zlib_stored(&raw);
    let mut out = Vec::with_capacity(64 + zlib.len());
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]); // PNG signature
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_chunk(&mut out, *b"IHDR", &ihdr);
    write_chunk(&mut out, *b"IDAT", &zlib);
    write_chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    const MAX_BLOCK: usize = 65_535;
    let blocks = data.len().div_ceil(MAX_BLOCK).max(1);
    let mut out = Vec::with_capacity(6 + data.len() + blocks * 5);
    out.extend_from_slice(&[0x78, 0x01]); // zlib header (DEFLATE, no compression)
    let mut pos = 0;
    while pos < data.len() || (pos == 0 && data.is_empty()) {
        let end = (pos + MAX_BLOCK).min(data.len());
        let final_block = end == data.len();
        let len = (end - pos) as u16;
        out.push(if final_block { 0x01 } else { 0x00 });
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&data[pos..end]);
        pos = end;
        if final_block {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(&kind, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in kind.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_label_strips_path_traversal_and_symbols() {
        assert_eq!(sanitize_label("../../evil name!"), "evil_name");
        assert_eq!(sanitize_label("///"), "capture");
        assert_eq!(
            output_path("win-card", 42),
            PathBuf::from("screenshots/win-card_42.png")
        );
    }

    #[test]
    fn encode_png_rgba_produces_valid_signature_and_dimensions() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255];
        let png = encode_png_rgba(2, 1, &rgba).unwrap();
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1);
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        assert!(encode_png_rgba(2, 2, &rgba).is_err());
    }
}
