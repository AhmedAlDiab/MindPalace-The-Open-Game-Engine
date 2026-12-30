//! Deterministic pure-Rust RFC 1952 gzip encoder (DEFLATE fixed Huffman + stored fallback).

/// Compress `data` into a deterministic RFC 1952 gzip byte stream (`MTIME=0`).
pub(crate) fn compress(data: &[u8]) -> Vec<u8> {
    let deflate = deflate_fixed(data);
    let body = if deflate.len() < stored_size(data.len()) {
        deflate
    } else {
        deflate_stored(data)
    };
    let mut out = Vec::with_capacity(10 + body.len() + 8);
    // RFC 1952 header: ID1, ID2, CM=8 (deflate), FLG=0, MTIME=0, XFL=2, OS=255
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x02, 0xff]);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32_ieee(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

fn stored_size(len: usize) -> usize {
    let blocks = len.div_ceil(65_535).max(1);
    len + blocks * 5
}

fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(stored_size(data.len()));
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
        return out;
    }
    let mut offset = 0usize;
    while offset < data.len() {
        let end = (offset + 65_535).min(data.len());
        let final_bit = u8::from(end == data.len());
        let len = (end - offset) as u16;
        out.push(final_bit);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&data[offset..end]);
        offset = end;
    }
    out
}

struct BitWriter {
    buf: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
            acc: 0,
            bits: 0,
        }
    }
    fn push(&mut self, value: u32, count: u32) {
        self.acc |= (value as u64) << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.buf.push(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }
    fn push_msb(&mut self, code: u32, len: u32) {
        self.push(code.reverse_bits() >> (32 - len), len);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.buf.push(self.acc as u8);
        }
        self.buf
    }
}

fn emit_fixed_lit(bw: &mut BitWriter, sym: u32) {
    if sym <= 143 {
        bw.push_msb(0b0011_0000 + sym, 8);
    } else if sym <= 255 {
        bw.push_msb(0b1_1001_0000 + (sym - 144), 9);
    } else if sym <= 279 {
        bw.push_msb(sym - 256, 7);
    } else {
        bw.push_msb(0b1100_0000 + (sym - 280), 8);
    }
}

fn emit_match(bw: &mut BitWriter, len: usize, dist: usize) {
    const L_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const L_BITS: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const D_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const D_BITS: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    let li = if len == 258 {
        28
    } else {
        (0..28).rfind(|&i| L_BASE[i] as usize <= len).unwrap_or(0)
    };
    emit_fixed_lit(bw, 257 + li as u32);
    if L_BITS[li] > 0 {
        bw.push((len - L_BASE[li] as usize) as u32, L_BITS[li] as u32);
    }
    let di = (0..30).rfind(|&i| D_BASE[i] as usize <= dist).unwrap_or(0);
    bw.push_msb(di as u32, 5);
    if D_BITS[di] > 0 {
        bw.push((dist - D_BASE[di] as usize) as u32, D_BITS[di] as u32);
    }
}

fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let mut head = vec![u32::MAX; HASH_SIZE];
    let mut bw = BitWriter::new(data.len() / 2 + 16);
    bw.push(1, 1); // BFINAL = 1
    bw.push(1, 2); // BTYPE = 01 (fixed Huffman)
    let mut i = 0usize;
    let len = data.len();
    while i < len {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 3 <= len {
            let h = hash3(&data[i..i + 3]) & (HASH_SIZE - 1);
            let prev = head[h];
            head[h] = i as u32;
            if prev != u32::MAX {
                let p = prev as usize;
                let dist = i - p;
                if dist <= 32_768 {
                    let max_m = (len - i).min(258);
                    let mut m = 0usize;
                    while m < max_m && data[p + m] == data[i + m] {
                        m += 1;
                    }
                    if m >= 3 {
                        best_len = m;
                        best_dist = dist;
                    }
                }
            }
        }
        if best_len >= 3 {
            emit_match(&mut bw, best_len, best_dist);
            let end = (i + best_len).min(len.saturating_sub(2));
            for j in (i + 1)..end {
                head[hash3(&data[j..j + 3]) & (HASH_SIZE - 1)] = j as u32;
            }
            i += best_len;
        } else {
            emit_fixed_lit(&mut bw, data[i] as u32);
            i += 1;
        }
    }
    emit_fixed_lit(&mut bw, 256);
    bw.finish()
}

fn hash3(b: &[u8]) -> usize {
    let v = (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16);
    (v.wrapping_mul(0x9e37_79b1) >> 17) as usize
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_is_deterministic_valid_and_compresses_repetitive_data() {
        let rep = vec![0x42u8; 64 * 1024];
        let a = compress(&rep);
        let b = compress(&rep);
        assert_eq!(a, b);
        assert_eq!(&a[..3], &[0x1f, 0x8b, 0x08]);
        assert!(
            a.len() < 4_096,
            "expected strong compression, got {}",
            a.len()
        );
        assert_eq!(&a[a.len() - 4..], &(rep.len() as u32).to_le_bytes());
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);

        let mut x = 0x1234_5678u32;
        let noise: Vec<u8> = (0..64 * 1024)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        assert!(compress(&noise).len() <= noise.len() + 64);
    }
}
