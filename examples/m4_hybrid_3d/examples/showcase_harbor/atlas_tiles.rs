//! Procedural cobblestone, quay wall, timber pier, foliage, and skiff sprites.

use super::canvas::{AtlasCanvas, hash, rgba_u8, uv};

pub const UV_COBBLE: [f32; 4] = uv_c(0, 0, 128, 128);
pub const UV_WALL: [f32; 4] = uv_c(128, 0, 128, 128);
pub const UV_TIMBER: [f32; 4] = uv_c(256, 0, 128, 128);
pub const UV_GLOW: [f32; 4] = uv_c(512, 0, 128, 128);
pub const UV_FOLIAGE: [f32; 4] = uv_c(640, 0, 128, 128);
pub const UV_SKIFF: [f32; 4] = uv_c(768, 0, 256, 128);

const fn uv_c(x: u32, y: u32, w: u32, h: u32) -> [f32; 4] {
    [
        (x as f32 + 0.5) / 1024.0,
        (y as f32 + 0.5) / 512.0,
        (x as f32 + w as f32 - 0.5) / 1024.0,
        (y as f32 + h as f32 - 0.5) / 512.0,
    ]
}

pub fn paint_tiles(c: &mut AtlasCanvas) {
    let _ = uv;
    paint_cobble(c, 0, 0);
    paint_wall(c, 128, 0);
    paint_timber(c, 256, 0);
    paint_shingle(c, 384, 0);
    paint_glow(c, 512, 0);
    paint_foliage(c, 640, 0);
    paint_skiff(c, 768, 0);
}

fn paint_cobble(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    for y in 0..128u32 {
        let row = y / 16;
        let ly = y % 16;
        let off = if row % 2 == 1 { 12 } else { 0 };
        for x in 0..128u32 {
            let sx = (x + off) % 128;
            let (col, lx) = (sx / 24, sx % 24);
            let h = hash(col, row, 19);
            let grain = hash(x / 2, y / 2, 71) * 0.08;
            let edge = lx < 2 || ly < 2;
            let hi = ly == 2 || lx == 2;
            let base = if edge {
                0.10 + grain * 0.4
            } else {
                0.24 + h * 0.14 + grain + if hi { 0.08 } else { 0.0 }
            };
            let warm = if h > 0.65 { 0.06 } else { 0.0 };
            let moss = if edge && hash(x / 4, y / 4, 103) > 0.62 {
                0.14
            } else {
                0.0
            };
            c.set(
                (ox + x) as i32,
                (oy + y) as i32,
                rgba_u8(base * 0.88 + warm, base * 0.90 + moss, base * 1.12, 1.0),
            );
        }
    }
}

fn paint_wall(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    for y in 0..128u32 {
        let row = y / 20;
        let ly = y % 20;
        let off = if row % 2 == 1 { 16 } else { 0 };
        let wet = (y as f32 / 128.0).powf(2.4);
        for x in 0..128u32 {
            let sx = (x + off) % 128;
            let (col, lx) = (sx / 32, sx % 32);
            let mortar = ly < 2 || lx < 2;
            let h = hash(col, row, 211);
            let n = hash(x / 2, y / 2, 233) * 0.07;
            let b = (if mortar { 0.09 } else { 0.25 + h * 0.12 + n }) * (1.0 - wet * 0.48);
            let moss = if wet > 0.42 && n > 0.03 {
                (wet - 0.42) * 0.26
            } else {
                0.0
            };
            c.set(
                (ox + x) as i32,
                (oy + y) as i32,
                rgba_u8(b * 0.86, b * 0.92 + moss, b * 1.08 + moss * 0.4, 1.0),
            );
        }
    }
}

fn paint_timber(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    for y in 0..128u32 {
        let plank = y / 16;
        let ly = y % 16;
        for x in 0..128u32 {
            let seam = ly == 0 || ly == 15 || (x + plank * 37) % 96 == 0;
            let grain = ((y as f32 * 0.9 + (x as f32 * 0.11).sin() * 2.5).sin() * 0.5 + 0.5) * 0.08;
            let pv = hash(plank, 3, 307) * 0.10;
            let nail = (ly == 4 || ly == 11) && ((x + plank * 37) % 96 == 4);
            let lum = if seam {
                0.08
            } else if nail {
                0.55
            } else {
                0.22 + pv + grain + if ly == 1 { 0.07 } else { 0.0 }
            };
            c.set(
                (ox + x) as i32,
                (oy + y) as i32,
                rgba_u8(lum * 1.24, lum * 0.82, lum * 0.54, 1.0),
            );
        }
    }
}

fn paint_shingle(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    for y in 0..128u32 {
        let row = y / 16;
        let ly = y % 16;
        let off = if row % 2 == 1 { 8 } else { 0 };
        for x in 0..128u32 {
            let lx = (x + off) % 16;
            let curve = ((lx as f32 - 8.0) / 8.0).powi(2) * 3.0;
            let edge = ly as f32 > 13.0 - curve;
            let lum = if edge {
                0.07
            } else {
                0.18 + hash((x + off) / 16, row, 409) * 0.10
            };
            c.set(
                (ox + x) as i32,
                (oy + y) as i32,
                rgba_u8(lum * 0.72, lum * 0.84, lum * 1.38, 1.0),
            );
        }
    }
}

fn paint_glow(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    for y in 0..128u32 {
        for x in 0..128u32 {
            let dx = (x as f32 - 63.5) / 63.5;
            let dy = (y as f32 - 63.5) / 63.5;
            let r = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let a = (1.0 - r).powf(2.5);
            c.set((ox + x) as i32, (oy + y) as i32, rgba_u8(1.0, 1.0, 1.0, a));
        }
    }
}

fn paint_foliage(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    // Crisp dark silhouetted pine/willow boughs catching subtle silver moonlight rims.
    let fx = ox as f32;
    let fy = oy as f32;
    let dark = [0.04, 0.08, 0.10, 0.96];
    let mid = [0.07, 0.14, 0.17, 0.95];
    let rim = [0.38, 0.56, 0.72, 0.55];
    // Main sweeping branch from upper-left corner.
    c.line(
        [fx + 2.0, fy + 8.0],
        [fx + 108.0, fy + 58.0],
        6.0,
        [0.05, 0.04, 0.05, 0.98],
    );
    c.line(
        [fx + 32.0, fy + 20.0],
        [fx + 82.0, fy + 92.0],
        3.5,
        [0.05, 0.04, 0.05, 0.95],
    );
    let twigs: &[([f32; 2], f32, f32)] = &[
        ([fx + 18.0, fy + 18.0], 0.5, 28.0),
        ([fx + 36.0, fy + 28.0], 0.7, 32.0),
        ([fx + 56.0, fy + 38.0], 0.9, 30.0),
        ([fx + 74.0, fy + 48.0], 1.1, 26.0),
        ([fx + 94.0, fy + 54.0], 0.8, 22.0),
        ([fx + 44.0, fy + 46.0], 1.3, 28.0),
        ([fx + 62.0, fy + 66.0], 1.4, 24.0),
        ([fx + 78.0, fy + 84.0], 1.2, 20.0),
    ];
    for &(origin, ang, len) in twigs {
        for k in 0..7 {
            let spread = ang + (k as f32 - 3.0) * 0.24;
            let nl = len * (0.68 + 0.32 * hash(k, ox, 577));
            let tip = [origin[0] + spread.cos() * nl, origin[1] + spread.sin() * nl];
            let col = if k % 3 == 0 { dark } else { mid };
            c.line(origin, tip, 3.0, col);
            if k == 0 || k == 6 {
                c.line(
                    [origin[0], origin[1] - 1.0],
                    [tip[0], tip[1] - 1.0],
                    1.2,
                    rim,
                );
            }
        }
    }
}

fn paint_skiff(c: &mut AtlasCanvas, ox: u32, oy: u32) {
    let (fx, fy) = (ox as f32, oy as f32);
    // Curved wooden rowboat hull.
    for x in 18..238i32 {
        let t = (x - 128) as f32 / 110.0;
        let keel = 92.0 - t.powi(2) * 34.0;
        let rim = 50.0 - t.powi(2) * 14.0;
        for y in rim as i32..=keel as i32 {
            let v = (y as f32 - rim) / (keel - rim).max(1.0);
            let plank = if (y % 9) == 0 { 0.68 } else { 1.0 };
            let r = (0.44 - v * 0.22) * plank;
            let g = (0.25 - v * 0.12) * plank;
            let b = (0.14 - v * 0.06) * plank;
            c.blend(fx as i32 + x, fy as i32 + y, [r, g, b, 1.0]);
        }
        // Highlight gunwale trim.
        c.rect(
            fx as i32 + x,
            fy as i32 + rim as i32,
            1,
            5,
            [0.58, 0.36, 0.20, 1.0],
        );
    }
    // Interior seats, cargo crate, oar & glowing bow lantern.
    c.rect(
        fx as i32 + 78,
        fy as i32 + 48,
        22,
        10,
        [0.38, 0.23, 0.13, 1.0],
    );
    c.rect(
        fx as i32 + 148,
        fy as i32 + 48,
        24,
        10,
        [0.38, 0.23, 0.13, 1.0],
    );
    c.rect(
        fx as i32 + 106,
        fy as i32 + 34,
        28,
        22,
        [0.52, 0.34, 0.19, 1.0],
    );
    c.line(
        [fx + 62.0, fy + 58.0],
        [fx + 148.0, fy + 94.0],
        5.0,
        [0.64, 0.44, 0.26, 1.0],
    );
    // Bow lantern post & warm glass.
    c.rect(
        fx as i32 + 216,
        fy as i32 + 18,
        4,
        26,
        [0.22, 0.18, 0.16, 1.0],
    );
    c.circle(fx + 218.0, fy + 22.0, 7.0, [1.0, 0.72, 0.26, 1.0]);
}
