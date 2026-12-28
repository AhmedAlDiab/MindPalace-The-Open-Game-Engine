//! Pure-Rust GIF89a palette quantization and variable-width LZW encoder.

/// Build the deterministic 256-color global palette (6x6x6 cube + grayscale + accents).
pub(crate) fn build_palette() -> [[u8; 3]; 256] {
    let mut pal = [[0u8; 3]; 256];
    let mut idx = 0;
    for r in 0..6u8 {
        for g in 0..6u8 {
            for b in 0..6u8 {
                pal[idx] = [r * 51, g * 51, b * 51];
                idx += 1;
            }
        }
    }
    for i in 0..32u8 {
        let v = ((i as u16) * 255 / 31) as u8;
        pal[idx] = [v, v, v];
        idx += 1;
    }
    let accents = [
        [0, 229, 255],
        [57, 255, 20],
        [255, 196, 0],
        [255, 64, 220],
        [255, 85, 85],
        [18, 20, 28],
        [128, 180, 255],
        [255, 255, 255],
    ];
    for c in accents {
        pal[idx] = c;
        idx += 1;
    }
    pal
}

/// Quantize an RGBA frame into palette indices deterministically.
pub(crate) fn quantize_frame(rgba: &[u8], pal: &[[u8; 3]; 256]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        let mut best_idx = ((px[0] as usize * 5 + 127) / 255) * 36
            + ((px[1] as usize * 5 + 127) / 255) * 6
            + ((px[2] as usize * 5 + 127) / 255);
        let mut best_dist = color_dist(r, g, b, pal[best_idx]);
        for (i, c) in pal.iter().enumerate().skip(216) {
            let d = color_dist(r, g, b, *c);
            if d < best_dist {
                best_dist = d;
                best_idx = i;
            }
        }
        out.push(best_idx as u8);
    }
    out
}

fn color_dist(r: i32, g: i32, b: i32, c: [u8; 3]) -> i32 {
    let (dr, dg, db) = (r - c[0] as i32, g - c[1] as i32, b - c[2] as i32);
    dr * dr + dg * dg + db * db
}

/// Emit the GIF89a header, global color table, and `NETSCAPE2.0` loop extension.
pub(crate) fn encode_header(width: u16, height: u16, pal: &[[u8; 3]; 256]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1024);
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&[0xF7, 0x00, 0x00]);
    for rgb in pal {
        out.extend_from_slice(rgb);
    }
    out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    out.extend_from_slice(b"NETSCAPE2.0");
    out.extend_from_slice(&[0x03, 0x01, 0x00, 0x00, 0x00]);
    out
}

/// Append one animated GIF89a frame block.
pub(crate) fn encode_frame(
    out: &mut Vec<u8>,
    width: u16,
    height: u16,
    delay_cs: u16,
    indices: &[u8],
) {
    out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
    out.extend_from_slice(&delay_cs.to_le_bytes());
    out.extend_from_slice(&[0x00, 0x00]);
    out.extend_from_slice(&[0x2C, 0x00, 0x00, 0x00, 0x00]);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.push(0x00);
    out.push(8);
    let compressed = lzw_encode(indices);
    for chunk in compressed.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0x00);
}

fn lzw_encode(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;
    const MAX_CODE: u16 = 4096;

    let mut out = Vec::with_capacity(indices.len() / 2 + 16);
    let mut bit_buf: u32 = 0;
    let mut bit_len: u32 = 0;
    let mut emit = |code: u16, width: u32| {
        bit_buf |= (code as u32) << bit_len;
        bit_len += width;
        while bit_len >= 8 {
            out.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_len -= 8;
        }
    };

    let mut dict = vec![u16::MAX; 4096 * 256];
    let mut used = Vec::<usize>::with_capacity(4096);
    let mut code_size = 9u32;
    let mut next_code = 258u16;
    emit(CLEAR, code_size);

    if let Some((&first, rest)) = indices.split_first() {
        let mut prefix = first as u16;
        for &byte in rest {
            let slot = (prefix as usize) * 256 + byte as usize;
            let entry = dict[slot];
            if entry != u16::MAX {
                prefix = entry;
            } else {
                emit(prefix, code_size);
                if next_code < MAX_CODE {
                    dict[slot] = next_code;
                    used.push(slot);
                    if next_code == (1 << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                    next_code += 1;
                } else {
                    emit(CLEAR, code_size);
                    for s in used.drain(..) {
                        dict[s] = u16::MAX;
                    }
                    code_size = 9;
                    next_code = 258;
                }
                prefix = byte as u16;
            }
        }
        emit(prefix, code_size);
    }
    emit(EOI, code_size);
    if bit_len > 0 {
        out.push((bit_buf & 0xFF) as u8);
    }
    out
}
