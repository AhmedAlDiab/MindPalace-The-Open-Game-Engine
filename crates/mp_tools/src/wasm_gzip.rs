//! Host-only deterministic gzip for WebAssembly v1 bytes.
//!
//! This private wire format accepts only this encoder's canonical output, not
//! arbitrary gzip members. Decoding checks framing, checksums and a caller cap.

use png::{DecodeOptions, Decoded, StreamingDecoder, UnfilterRegion};

const MAGIC: &[u8; 8] = b"\0asm\x01\0\0\0";
const HEADER: [u8; 10] = [31, 139, 8, 0, 0, 0, 0, 0, 2, 255];
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Encode WebAssembly v1 bytes as canonical, deterministic level-9 gzip.
///
/// Returns an error for a missing v1 magic, an unsupported length (the PNG row
/// width must fit 31 bits), allocation failure or a PNG encoding/framing error.
pub fn encode(wasm: &[u8]) -> Result<Vec<u8>, String> {
    if !wasm.starts_with(MAGIC) {
        return Err("expected WebAssembly v1 magic".into());
    }
    let width = row_width(wasm.len())?;
    let mut image = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut image, width, 1);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_deflate_compression(png::DeflateCompression::Level(9));
        enc.set_filter(png::Filter::NoFilter);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&wasm[1..])
            .map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    let zlib = extract_zlib(&image, width)?;
    if zlib.len() < 6
        || zlib[0] & 15 != 8
        || zlib[0] >> 4 > 7
        || !u16::from_be_bytes([zlib[0], zlib[1]]).is_multiple_of(31)
        || zlib[1] & 32 != 0
    {
        return Err("invalid zlib framing".into());
    }
    let raw = &zlib[2..zlib.len() - 4];
    let capacity = raw.len().checked_add(18).ok_or("gzip length overflow")?;
    let mut gzip = Vec::new();
    gzip.try_reserve_exact(capacity)
        .map_err(|e| e.to_string())?;
    gzip.extend_from_slice(&HEADER);
    gzip.extend_from_slice(raw);
    gzip.extend_from_slice(&crc32(wasm).to_le_bytes());
    let size = u32::try_from(wasm.len()).map_err(|e| e.to_string())?;
    gzip.extend_from_slice(&size.to_le_bytes());
    Ok(gzip)
}

/// Decode only canonical output of [`encode`], bounded by `max_bytes`.
///
/// Returns an error for invalid framing, checksums, magic, noncanonical or
/// trailing data, an advertised size outside `8..=max_bytes`, allocation failure
/// or expansion beyond the advertised size. This is not a general gzip reader.
pub fn decode(gzip: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    if gzip.len() < 18 || gzip[..10] != HEADER {
        return Err("invalid canonical gzip header".into());
    }
    let trailer = gzip.len().checked_sub(8).ok_or("missing gzip trailer")?;
    let expected_crc = u32::from_le_bytes(gzip[trailer..][..4].try_into().unwrap());
    let size = u32::from_le_bytes(gzip[trailer..][4..].try_into().unwrap());
    let n = usize::try_from(size).map_err(|e| e.to_string())?;
    if n < 8 || n > max_bytes {
        return Err("gzip size exceeds cap or is below wasm minimum".into());
    }
    let width = row_width(n)?;
    let capacity = n.checked_add(1).ok_or("gzip output size overflow")?;
    let raw = &gzip[10..trailer];
    let idat_len = raw.len().checked_add(6).ok_or("IDAT length overflow")?;
    let idat_len = u32::try_from(idat_len).map_err(|e| e.to_string())?;
    if idat_len > 0x7fff_ffff {
        return Err("IDAT length exceeds PNG limit".into());
    }
    let ihdr = png_chunk(b"IHDR", &row_header(width))?;
    let iend = png_chunk(b"IEND", &[])?;
    let mut idat = [0; 8];
    idat[..4].copy_from_slice(&idat_len.to_be_bytes());
    idat[4..].copy_from_slice(b"IDAT");
    let zlib = [0x78, 0xda];
    let adler = [0; 4];
    let checksum = crc32_parts(&[b"IDAT", &zlib, raw, &adler]).to_be_bytes();
    let parts: [&[u8]; 8] = [
        PNG_SIGNATURE,
        &ihdr,
        &idat,
        &zlib,
        raw,
        &adler,
        &checksum,
        &iend,
    ];
    let mut out = Vec::new();
    out.try_reserve_exact(capacity).map_err(|e| e.to_string())?;
    out.resize(capacity, 0);
    let mut opts = DecodeOptions::default();
    opts.set_ignore_adler32(true);
    opts.set_ignore_crc(false);
    opts.set_skip_ancillary_crc_failures(false);
    let mut decoder = StreamingDecoder::new_with_options(opts);
    let mut region = UnfilterRegion::default();
    let mut flushed = false;
    let mut ended = false;
    for mut input in parts {
        while !input.is_empty() {
            if ended {
                return Err("trailing PNG framing".into());
            }
            let before = region.filled;
            let (used, event) = decoder
                .update(input, Some(&mut region.as_buf(&mut out)))
                .map_err(|e| e.to_string())?;
            if used > input.len() || region.filled > n {
                return Err("invalid gzip expansion".into());
            }
            let flush = matches!(event, Decoded::ImageDataFlushed);
            if used == 0 && region.filled == before && (!flush || flushed) {
                return Err("gzip decoder stalled".into());
            }
            match event {
                Decoded::ImageDataFlushed if !flushed => flushed = true,
                Decoded::ChunkComplete(kind) if kind == png::chunk::IEND => ended = true,
                Decoded::ImageDataFlushed
                | Decoded::BadAncillaryChunk(_)
                | Decoded::SkippedAncillaryChunk(_) => return Err("invalid PNG framing".into()),
                _ => {}
            }
            input = &input[used..];
        }
    }
    if !flushed || !ended || region.filled != n || region.available != n {
        return Err("incomplete gzip stream".into());
    }
    out.truncate(n);
    if !out.starts_with(MAGIC) || crc32(&out) != expected_crc {
        return Err("invalid wasm gzip payload".into());
    }
    if encode(&out)?.as_slice() != gzip {
        return Err("noncanonical or trailing gzip data".into());
    }
    Ok(out)
}

fn row_width(n: usize) -> Result<u32, String> {
    let n = u32::try_from(n).map_err(|e| e.to_string())?;
    let width = n.checked_sub(1).ok_or("missing wasm row")?;
    if n < 8 || width > 0x7fff_ffff {
        return Err("unsupported wasm row width".into());
    }
    Ok(width)
}

fn row_header(width: u32) -> [u8; 13] {
    let mut header = [0; 13];
    header[..4].copy_from_slice(&width.to_be_bytes());
    header[4..8].copy_from_slice(&1u32.to_be_bytes());
    header[8] = 8;
    header
}

fn png_chunk(kind: &[u8; 4], payload: &[u8]) -> Result<Vec<u8>, String> {
    let len = u32::try_from(payload.len()).map_err(|e| e.to_string())?;
    let capacity = payload.len().checked_add(12).ok_or("PNG chunk overflow")?;
    let mut chunk = Vec::new();
    chunk
        .try_reserve_exact(capacity)
        .map_err(|e| e.to_string())?;
    chunk.extend_from_slice(&len.to_be_bytes());
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(payload);
    chunk.extend_from_slice(&crc32_parts(&[kind, payload]).to_be_bytes());
    Ok(chunk)
}

fn extract_zlib(image: &[u8], width: u32) -> Result<Vec<u8>, String> {
    if !image.starts_with(PNG_SIGNATURE) {
        return Err("invalid PNG signature".into());
    }
    let mut offset = 8usize;
    let mut state = 0;
    let mut zlib = Vec::new();
    while offset < image.len() {
        let prefix_end = offset.checked_add(8).ok_or("PNG prefix overflow")?;
        let prefix = image.get(offset..prefix_end).ok_or("truncated PNG chunk")?;
        let len = u32::from_be_bytes(prefix[..4].try_into().unwrap());
        if len > 0x7fff_ffff {
            return Err("invalid PNG chunk length".into());
        }
        let len = usize::try_from(len).map_err(|e| e.to_string())?;
        let payload_end = prefix_end.checked_add(len).ok_or("PNG payload overflow")?;
        let end = payload_end.checked_add(4).ok_or("PNG CRC overflow")?;
        let payload = image
            .get(prefix_end..payload_end)
            .ok_or("truncated PNG payload")?;
        let checksum = image.get(payload_end..end).ok_or("truncated PNG CRC")?;
        let kind = &prefix[4..];
        if checksum != crc32_parts(&[kind, payload]).to_be_bytes() {
            return Err("invalid PNG CRC".into());
        }
        match (state, kind) {
            (0, b"IHDR") if payload == row_header(width) => state = 1,
            (1 | 2, b"IDAT") => {
                zlib.len().checked_add(len).ok_or("IDAT total overflow")?;
                zlib.try_reserve_exact(len).map_err(|e| e.to_string())?;
                zlib.extend_from_slice(payload);
                state = 2;
            }
            (2, b"IEND") if payload.is_empty() && end == image.len() => return Ok(zlib),
            _ => return Err("invalid PNG chunk order or framing".into()),
        }
        offset = end;
    }
    Err("missing PNG IEND".into())
}

fn crc32(bytes: &[u8]) -> u32 {
    crc32_parts(&[bytes])
}

fn crc32_parts(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for part in parts {
        for byte in *part {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
    }
    !crc
}

#[cfg(test)]
#[path = "wasm_gzip_tests.rs"]
mod tests;
