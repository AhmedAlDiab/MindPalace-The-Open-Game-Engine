//! Procedural metal, crystal, armor, velvet fabric, and radial glow textures.

use super::textures::{fbm, to_u8};

pub fn gen_bronze(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let brush = fbm(x as f32 / 4.0, y as f32 / 32.0, 64, 121);
            let patina = fbm(x as f32 / 16.0, y as f32 / 16.0, 16, 199);
            let band = ((y as f32 / dim as f32) * core::f32::consts::TAU * 6.0)
                .sin()
                .abs();
            let v = if patina > 0.64 {
                (patina - 0.64) * 1.8
            } else {
                0.0
            };
            let lum = 0.48 + brush * 0.28 + band * 0.10;
            let i = ((y * dim + x) * 4) as usize;
            out[i] = to_u8(lum * 0.92 * (1.0 - v) + 0.18 * v);
            out[i + 1] = to_u8(lum * 0.64 * (1.0 - v) + 0.48 * v);
            out[i + 2] = to_u8(lum * 0.28 * (1.0 - v) + 0.42 * v);
            out[i + 3] = 255;
        }
    }
    out
}

pub fn gen_crystal(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        let v = y as f32 / dim as f32;
        for x in 0..dim {
            let u = x as f32 / dim as f32;
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 16, 311);
            let va = ((u * 8.0 + v * 4.0 + n * 1.4).sin().abs() < 0.08) as u8 as f32;
            let vb = (((u * 6.0 - v * 10.0) + n).sin().abs() < 0.06) as u8 as f32;
            let rune = if (y % 48 == 24) && (x % 32 > 8 && x % 32 < 24) {
                0.55
            } else {
                0.0
            };
            let glow = (va * 0.7 + vb * 0.5 + rune).clamp(0.0, 1.0);
            let base = 0.45 + n * 0.35 + glow * 0.55;
            let i = ((y * dim + x) * 4) as usize;
            out[i] = to_u8(base * 0.28 + glow * 0.55);
            out[i + 1] = to_u8(base * 0.86 + glow * 0.30);
            out[i + 2] = to_u8(base);
            out[i + 3] = 255;
        }
    }
    out
}

pub fn gen_armor(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let brush = fbm(x as f32 / 6.0, y as f32 / 24.0, 32, 421);
            let wear = fbm(x as f32 / 14.0, y as f32 / 14.0, 16, 487);
            let edge = (x % 128 < 2) || (y % 128 < 2);
            let hi = (x % 128 == 2) || (y % 128 == 2);
            let lum = if edge {
                0.24
            } else if hi {
                0.76
            } else {
                0.44 + brush * 0.20 + wear * 0.12
            };
            let i = ((y * dim + x) * 4) as usize;
            out[i] = to_u8(lum * 0.88);
            out[i + 1] = to_u8(lum * 0.94);
            out[i + 2] = to_u8(lum * 1.12);
            out[i + 3] = 255;
        }
    }
    out
}

pub fn gen_fabric(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let weave = if (x + y) % 4 < 2 { 0.04 } else { -0.04 };
            let fold = ((x as f32 / dim as f32) * core::f32::consts::TAU * 3.0).sin() * 0.10;
            let n = fbm(x as f32 / 10.0, y as f32 / 10.0, 16, 613);
            let lum = (0.58 + weave + fold + n * 0.16).clamp(0.18, 0.96);
            let i = ((y * dim + x) * 4) as usize;
            if y > dim - 10 {
                out[i] = to_u8(0.82 * lum);
                out[i + 1] = to_u8(0.62 * lum);
                out[i + 2] = to_u8(0.24 * lum);
            } else {
                out[i] = to_u8(lum);
                out[i + 1] = to_u8(lum * 0.92);
                out[i + 2] = to_u8(lum * 0.95);
            }
            out[i + 3] = 255;
        }
    }
    out
}

pub fn gen_soft_glow(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    let c = (dim as f32 - 1.0) * 0.5;
    for y in 0..dim {
        for x in 0..dim {
            let (dx, dy) = ((x as f32 - c) / c, (y as f32 - c) / c);
            let r = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let i = ((y * dim + x) * 4) as usize;
            out[i] = 255;
            out[i + 1] = 255;
            out[i + 2] = 255;
            out[i + 3] = to_u8((1.0 - r).powf(2.6));
        }
    }
    out
}
