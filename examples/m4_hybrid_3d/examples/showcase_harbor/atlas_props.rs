//! Lanterns, lantern spirit, pier bollards, crates, and 6 RPG item icons.

use super::canvas::AtlasCanvas;

pub const UV_LANTERN_WARM: [f32; 4] = uv_c(0, 384, 64, 64);
pub const UV_LANTERN_CORAL: [f32; 4] = uv_c(64, 384, 64, 64);
pub const UV_SPIRIT: [f32; 4] = uv_c(128, 384, 64, 64);
pub const UV_BOLLARD: [f32; 4] = uv_c(192, 384, 64, 64);
pub const UV_CRATE: [f32; 4] = uv_c(256, 384, 64, 64);
pub const UV_ITEMS: [[f32; 4]; 6] = [
    uv_c(384, 384, 64, 64),
    uv_c(448, 384, 64, 64),
    uv_c(512, 384, 64, 64),
    uv_c(576, 384, 64, 64),
    uv_c(640, 384, 64, 64),
    uv_c(704, 384, 64, 64),
];

const fn uv_c(x: u32, y: u32, w: u32, h: u32) -> [f32; 4] {
    [
        (x as f32 + 0.5) / 1024.0,
        (y as f32 + 0.5) / 512.0,
        (x as f32 + w as f32 - 0.5) / 1024.0,
        (y as f32 + h as f32 - 0.5) / 512.0,
    ]
}

pub fn paint_props_and_items(c: &mut AtlasCanvas) {
    paint_lantern(c, 0, 384, [1.0, 0.66, 0.18]);
    paint_lantern(c, 64, 384, [1.0, 0.30, 0.18]);
    paint_spirit(c, 128, 384);
    paint_bollard(c, 192, 384);
    paint_crate(c, 256, 384);
    paint_item_lantern(c, 384, 384);
    paint_item_compass(c, 448, 384);
    paint_item_potion(c, 512, 384);
    paint_item_key(c, 576, 384);
    paint_item_map(c, 640, 384);
    paint_item_grapple(c, 704, 384);
}

fn paint_lantern(c: &mut AtlasCanvas, ox: i32, oy: i32, col: [f32; 3]) {
    let (cx, cy) = (ox as f32 + 32.0, oy as f32 + 30.0);
    c.rect(ox + 30, oy + 4, 4, 12, [0.16, 0.12, 0.10, 1.0]);
    c.ellipse(cx, cy, 16.0, 18.0, [col[0], col[1], col[2], 1.0]);
    c.ellipse(cx, cy, 10.0, 13.0, [1.0, 0.94, 0.68, 0.85]);
    c.rect(ox + 22, oy + 12, 20, 4, [0.14, 0.10, 0.08, 1.0]);
    c.rect(ox + 22, oy + 44, 20, 4, [0.14, 0.10, 0.08, 1.0]);
    c.rect(ox + 30, oy + 48, 4, 11, [0.85, 0.24, 0.16, 1.0]);
}

fn paint_spirit(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let (cx, cy) = (ox as f32 + 32.0, oy as f32 + 30.0);
    c.circle(cx, cy, 24.0, [0.18, 0.86, 0.98, 0.35]);
    c.circle(cx, cy, 14.0, [0.55, 0.98, 1.0, 0.95]);
    c.circle(cx, cy, 8.0, [1.0, 1.0, 0.92, 1.0]);
    c.circle(cx - 4.0, cy - 1.0, 2.2, [0.06, 0.16, 0.26, 1.0]);
    c.circle(cx + 4.0, cy - 1.0, 2.2, [0.06, 0.16, 0.26, 1.0]);
}

fn paint_bollard(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 20, oy + 8, 24, 52, [0.28, 0.19, 0.12, 1.0]);
    c.rect(ox + 20, oy + 8, 6, 52, [0.40, 0.28, 0.18, 1.0]);
    c.rect(ox + 16, oy + 6, 32, 6, [0.36, 0.25, 0.16, 1.0]);
    for ry in [24, 30, 36] {
        c.rect(ox + 18, oy + ry, 28, 4, [0.72, 0.56, 0.34, 1.0]);
    }
}

fn paint_crate(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 8, oy + 18, 48, 40, [0.38, 0.24, 0.14, 1.0]);
    c.rect(ox + 8, oy + 18, 48, 5, [0.54, 0.36, 0.22, 1.0]);
    c.rect(ox + 8, oy + 53, 48, 5, [0.24, 0.14, 0.08, 1.0]);
    c.line(
        [ox as f32 + 12.0, oy as f32 + 22.0],
        [ox as f32 + 52.0, oy as f32 + 54.0],
        4.0,
        [0.50, 0.32, 0.18, 1.0],
    );
    c.rect(ox + 8, oy + 18, 5, 40, [0.26, 0.16, 0.10, 1.0]);
    c.rect(ox + 51, oy + 18, 5, 40, [0.26, 0.16, 0.10, 1.0]);
}

fn paint_item_lantern(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox as f32 + 32.0;
    c.line(
        [cx - 8.0, oy as f32 + 12.0],
        [cx + 8.0, oy as f32 + 12.0],
        3.0,
        [0.88, 0.68, 0.28, 1.0],
    );
    c.rect(ox + 18, oy + 16, 28, 5, [0.82, 0.62, 0.24, 1.0]);
    c.rect(ox + 20, oy + 21, 24, 24, [1.0, 0.72, 0.22, 1.0]);
    c.circle(cx, oy as f32 + 33.0, 7.0, [1.0, 0.96, 0.72, 1.0]);
    c.rect(ox + 18, oy + 45, 28, 6, [0.76, 0.56, 0.20, 1.0]);
}

fn paint_item_compass(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let (cx, cy) = (ox as f32 + 32.0, oy as f32 + 32.0);
    c.circle(cx, cy, 20.0, [0.88, 0.68, 0.28, 1.0]);
    c.circle(cx, cy, 15.0, [0.10, 0.14, 0.22, 1.0]);
    c.line(
        [cx - 8.0, cy + 8.0],
        [cx + 9.0, cy - 9.0],
        4.0,
        [0.95, 0.26, 0.24, 1.0],
    );
    c.line([cx - 8.0, cy + 8.0], [cx, cy], 4.0, [0.86, 0.90, 0.96, 1.0]);
    c.circle(cx, cy, 3.0, [0.96, 0.84, 0.42, 1.0]);
}

fn paint_item_potion(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox as f32 + 32.0;
    c.rect(ox + 26, oy + 12, 12, 8, [0.72, 0.54, 0.34, 1.0]);
    c.rect(ox + 27, oy + 20, 10, 8, [0.72, 0.86, 0.96, 0.85]);
    c.circle(cx, oy as f32 + 39.0, 15.0, [0.72, 0.86, 0.96, 0.72]);
    c.circle(cx, oy as f32 + 41.0, 12.0, [0.92, 0.18, 0.28, 1.0]);
    c.circle(cx - 4.0, oy as f32 + 37.0, 3.5, [1.0, 0.72, 0.76, 0.9]);
}

fn paint_item_key(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let (cx, cy) = (ox as f32 + 22.0, oy as f32 + 24.0);
    c.circle(cx, cy, 11.0, [0.96, 0.76, 0.28, 1.0]);
    c.circle(cx, cy, 5.0, [0.12, 0.10, 0.08, 1.0]);
    c.line(
        [cx + 7.0, cy + 7.0],
        [ox as f32 + 48.0, oy as f32 + 48.0],
        5.5,
        [0.96, 0.76, 0.28, 1.0],
    );
    c.line(
        [ox as f32 + 42.0, oy as f32 + 42.0],
        [ox as f32 + 48.0, oy as f32 + 36.0],
        4.5,
        [0.96, 0.76, 0.28, 1.0],
    );
}

fn paint_item_map(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 12, oy + 14, 40, 36, [0.88, 0.78, 0.56, 1.0]);
    c.rect(ox + 12, oy + 14, 40, 5, [0.68, 0.54, 0.34, 1.0]);
    c.rect(ox + 12, oy + 45, 40, 5, [0.68, 0.54, 0.34, 1.0]);
    c.line(
        [ox as f32 + 18.0, oy as f32 + 24.0],
        [ox as f32 + 44.0, oy as f32 + 38.0],
        2.5,
        [0.24, 0.44, 0.62, 1.0],
    );
    c.circle(
        ox as f32 + 42.0,
        oy as f32 + 28.0,
        4.0,
        [0.88, 0.22, 0.18, 1.0],
    );
}

fn paint_item_grapple(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox as f32 + 32.0;
    c.line(
        [cx, oy as f32 + 52.0],
        [cx, oy as f32 + 16.0],
        4.5,
        [0.76, 0.82, 0.90, 1.0],
    );
    c.line(
        [cx, oy as f32 + 16.0],
        [cx - 14.0, oy as f32 + 28.0],
        4.5,
        [0.76, 0.82, 0.90, 1.0],
    );
    c.line(
        [cx, oy as f32 + 16.0],
        [cx + 14.0, oy as f32 + 28.0],
        4.5,
        [0.76, 0.82, 0.90, 1.0],
    );
    c.circle(cx, oy as f32 + 48.0, 5.0, [0.82, 0.64, 0.28, 1.0]);
}
