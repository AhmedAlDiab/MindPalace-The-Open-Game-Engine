//! Procedural multi-story harbor buildings, lighthouse, and traveler sprites.

use super::canvas::{AtlasCanvas, hash};

pub const UV_TAVERN: [f32; 4] = uv_c(0, 128, 256, 256);
pub const UV_SHOP: [f32; 4] = uv_c(256, 128, 224, 256);
pub const UV_BOATHOUSE: [f32; 4] = uv_c(480, 128, 224, 256);
pub const UV_LIGHTHOUSE: [f32; 4] = uv_c(704, 128, 128, 192);
pub const UV_TRAVELER: [f32; 4] = uv_c(832, 128, 192, 256);

const fn uv_c(x: u32, y: u32, w: u32, h: u32) -> [f32; 4] {
    [
        (x as f32 + 0.5) / 1024.0,
        (y as f32 + 0.5) / 512.0,
        (x as f32 + w as f32 - 0.5) / 1024.0,
        (y as f32 + h as f32 - 0.5) / 512.0,
    ]
}

pub fn paint_buildings(c: &mut AtlasCanvas) {
    paint_tavern(c, 0, 128);
    paint_shop(c, 256, 128);
    paint_boathouse(c, 480, 128);
    paint_lighthouse(c, 704, 128);
    paint_traveler(c, 832, 128);
}

fn draw_window(c: &mut AtlasCanvas, x: i32, y: i32, w: i32, h: i32, warm: [f32; 3]) {
    c.rect(x - 3, y - 3, w + 6, h + 6, [0.16, 0.11, 0.08, 1.0]);
    for py in y..(y + h) {
        let t = (py - y) as f32 / h.max(1) as f32;
        let k = 0.72 + 0.28 * (1.0 - t);
        c.rect(x, py, w, 1, [warm[0] * k, warm[1] * k, warm[2] * k, 1.0]);
    }
    c.rect(x + w / 2 - 1, y, 2, h, [0.14, 0.09, 0.06, 1.0]);
    c.rect(x, y + h / 2 - 1, w, 2, [0.14, 0.09, 0.06, 1.0]);
    c.rect(x - 5, y + h + 2, w + 10, 4, [0.24, 0.17, 0.12, 1.0]);
}

fn draw_roof_gable(c: &mut AtlasCanvas, ox: i32, oy: i32, w: i32, peak_h: i32, tint: [f32; 3]) {
    for y in 0..peak_h {
        let t = y as f32 / peak_h as f32;
        let half = ((w as f32 * 0.5) * t + 8.0) as i32;
        let cx = ox + w / 2;
        let row = y / 10;
        let shade = if y % 10 == 9 {
            0.65
        } else {
            0.90 + 0.18 * hash(row as u32, 4, 601)
        };
        c.rect(
            cx - half,
            oy + y,
            half * 2,
            1,
            [tint[0] * shade, tint[1] * shade, tint[2] * shade, 1.0],
        );
    }
    // Crisp moonlight eave rim.
    c.rect(ox + 6, oy + peak_h - 4, w - 12, 4, [0.28, 0.36, 0.52, 0.65]);
}

fn paint_tavern(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    // Stone chimney.
    c.rect(ox + 186, oy + 14, 28, 72, [0.22, 0.22, 0.28, 1.0]);
    // Lower stone plinth & plaster upper facade.
    c.rect(ox + 22, oy + 168, 212, 88, [0.24, 0.23, 0.27, 1.0]);
    c.rect(ox + 16, oy + 82, 224, 92, [0.36, 0.28, 0.22, 1.0]);
    // Timber framing beams.
    for &bx in &[16, 72, 128, 184, 232] {
        c.rect(ox + bx, oy + 82, 8, 92, [0.15, 0.10, 0.07, 1.0]);
    }
    c.rect(ox + 14, oy + 168, 228, 8, [0.14, 0.09, 0.06, 1.0]);
    draw_roof_gable(c, ox, oy + 10, 256, 76, [0.15, 0.19, 0.34]);
    // Glowing upper windows.
    for &wx in &[34, 92, 150, 200] {
        draw_window(c, ox + wx, oy + 106, 28, 38, [1.0, 0.72, 0.28]);
    }
    // Warm tavern doorway & lower leaded windows.
    c.rect(ox + 106, oy + 190, 44, 66, [0.18, 0.11, 0.07, 1.0]);
    draw_window(c, ox + 114, oy + 198, 28, 28, [1.0, 0.64, 0.22]);
    draw_window(c, ox + 40, oy + 194, 42, 34, [1.0, 0.68, 0.24]);
    draw_window(c, ox + 174, oy + 194, 42, 34, [1.0, 0.68, 0.24]);
    // Hanging tavern sign.
    c.rect(ox + 196, oy + 176, 36, 4, [0.10, 0.08, 0.07, 1.0]);
    c.rect(ox + 206, oy + 180, 26, 18, [0.46, 0.24, 0.12, 1.0]);
    c.circle(
        ox as f32 + 219.0,
        oy as f32 + 189.0,
        5.0,
        [1.0, 0.80, 0.34, 1.0],
    );
}

fn paint_shop(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 18, oy + 88, 188, 168, [0.28, 0.25, 0.30, 1.0]);
    c.rect(ox + 18, oy + 174, 188, 82, [0.21, 0.22, 0.28, 1.0]);
    draw_roof_gable(c, ox, oy + 20, 224, 70, [0.28, 0.15, 0.18]);
    // Timber crossbeams.
    for &bx in &[18, 108, 198] {
        c.rect(ox + bx, oy + 88, 8, 86, [0.14, 0.09, 0.06, 1.0]);
    }
    draw_window(c, ox + 42, oy + 106, 44, 42, [1.0, 0.78, 0.36]);
    draw_window(c, ox + 134, oy + 106, 44, 42, [0.42, 0.88, 0.96]);
    // Striped crimson & cream market awning over shop front.
    for sx in 0..10i32 {
        let col = if sx % 2 == 0 {
            [0.68, 0.16, 0.18, 1.0]
        } else {
            [0.88, 0.78, 0.62, 1.0]
        };
        c.rect(ox + 12 + sx * 20, oy + 162, 20, 22, col);
        c.circle(
            ox as f32 + 22.0 + sx as f32 * 20.0,
            oy as f32 + 184.0,
            10.0,
            col,
        );
    }
    draw_window(c, ox + 36, oy + 200, 62, 36, [1.0, 0.66, 0.24]);
    draw_window(c, ox + 124, oy + 200, 58, 36, [1.0, 0.74, 0.30]);
}

fn paint_boathouse(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 16, oy + 82, 192, 174, [0.22, 0.20, 0.22, 1.0]);
    for y in (84..256).step_by(12) {
        c.rect(ox + 16, oy + y, 192, 2, [0.10, 0.08, 0.09, 1.0]);
    }
    draw_roof_gable(c, ox, oy + 16, 224, 68, [0.14, 0.22, 0.30]);
    draw_window(c, ox + 88, oy + 102, 48, 38, [1.0, 0.72, 0.30]);
    // Arched dark boat slip with warm interior rim glow.
    c.rect(ox + 56, oy + 178, 112, 78, [0.05, 0.07, 0.12, 1.0]);
    c.circle(
        ox as f32 + 112.0,
        oy as f32 + 182.0,
        56.0,
        [0.05, 0.07, 0.12, 1.0],
    );
    c.rect(ox + 68, oy + 228, 88, 26, [0.12, 0.22, 0.34, 0.55]);
    // Hanging orange lifebuoy on left wall.
    c.circle(
        ox as f32 + 34.0,
        oy as f32 + 186.0,
        12.0,
        [0.85, 0.26, 0.18, 1.0],
    );
    c.circle(
        ox as f32 + 34.0,
        oy as f32 + 186.0,
        6.0,
        [0.22, 0.20, 0.22, 1.0],
    );
}

fn paint_lighthouse(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox + 64;
    for y in 42..188i32 {
        let t = (y - 42) as f32 / 146.0;
        let hw = 18.0 + t * 26.0;
        let stripe = ((y - 42) / 28) % 2 == 0;
        let col = if stripe {
            [0.62, 0.60, 0.66, 1.0]
        } else {
            [0.54, 0.18, 0.18, 1.0]
        };
        c.rect(cx - hw as i32, oy + y, (hw * 2.0) as i32, 1, col);
    }
    // Glowing beacon gallery & dome.
    c.rect(cx - 22, oy + 38, 44, 6, [0.14, 0.14, 0.18, 1.0]);
    c.rect(cx - 14, oy + 16, 28, 22, [1.0, 0.86, 0.42, 1.0]);
    c.circle(cx as f32, oy as f32 + 16.0, 16.0, [0.18, 0.20, 0.28, 1.0]);
    c.rect(cx - 2, oy, 4, 8, [0.24, 0.26, 0.34, 1.0]);
}

fn paint_traveler(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox as f32 + 96.0;
    let fy = oy as f32;
    // Boots & stance.
    c.rect(ox + 76, oy + 208, 16, 34, [0.14, 0.10, 0.08, 1.0]);
    c.rect(ox + 102, oy + 208, 16, 34, [0.14, 0.10, 0.08, 1.0]);
    // Deep teal hooded traveler cloak with warm golden rim facing her lantern.
    for y in 92..216i32 {
        let t = (y - 92) as f32 / 124.0;
        let hw = 22.0 + t * 28.0;
        let fold = ((y as f32 * 0.22).sin() * 0.04) + (1.0 - t) * 0.06;
        c.rect(
            (cx - hw) as i32,
            oy + y,
            (hw * 2.0) as i32,
            1,
            [0.09 + fold * 0.3, 0.28 + fold, 0.36 + fold, 1.0],
        );
        c.rect(
            (cx + hw - 5.0) as i32,
            oy + y,
            5,
            1,
            [0.98, 0.74, 0.30, 0.65],
        );
    }
    // Gold hem trim & leather satchel strap.
    c.rect(ox + 48, oy + 210, 96, 6, [0.85, 0.64, 0.24, 1.0]);
    c.line(
        [cx - 20.0, fy + 106.0],
        [cx + 22.0, fy + 168.0],
        8.0,
        [0.38, 0.21, 0.11, 1.0],
    );
    c.rect(ox + 108, oy + 158, 22, 22, [0.46, 0.26, 0.12, 1.0]);
    // Crimson flowing scarf.
    c.ellipse(cx, fy + 100.0, 28.0, 12.0, [0.78, 0.16, 0.20, 1.0]);
    c.line(
        [cx - 18.0, fy + 102.0],
        [cx - 48.0, fy + 132.0],
        11.0,
        [0.72, 0.14, 0.18, 1.0],
    );
    // Head & wide-brimmed traveler hat.
    c.circle(cx, fy + 76.0, 18.0, [0.92, 0.76, 0.62, 1.0]);
    c.circle(cx + 6.0, fy + 74.0, 2.5, [0.10, 0.10, 0.14, 1.0]);
    c.ellipse(cx, fy + 62.0, 42.0, 10.0, [0.12, 0.16, 0.24, 1.0]);
    c.ellipse(cx, fy + 48.0, 24.0, 18.0, [0.16, 0.22, 0.32, 1.0]);
    c.ellipse(cx + 16.0, fy + 50.0, 9.0, 12.0, [1.0, 0.76, 0.32, 0.42]);
    c.rect(ox + 72, oy + 54, 48, 5, [0.85, 0.64, 0.24, 1.0]);
    // Raised brass lantern staff on the right side.
    c.line(
        [cx + 34.0, fy + 236.0],
        [cx + 58.0, fy + 74.0],
        7.0,
        [0.32, 0.20, 0.11, 1.0],
    );
    c.line(
        [cx + 58.0, fy + 74.0],
        [cx + 76.0, fy + 82.0],
        5.0,
        [0.32, 0.20, 0.11, 1.0],
    );
    c.circle(cx + 76.0, fy + 98.0, 13.0, [1.0, 0.76, 0.28, 1.0]);
    c.circle(cx + 76.0, fy + 98.0, 7.0, [1.0, 0.96, 0.72, 1.0]);
}
