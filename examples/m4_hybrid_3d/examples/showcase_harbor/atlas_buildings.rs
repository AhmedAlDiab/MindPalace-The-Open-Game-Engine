//! Procedural multi-story harbor buildings, lighthouse, and traveler sprites.

use super::atlas_characters::{paint_lighthouse, paint_traveler};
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

#[derive(Clone, Copy)]
enum WinStyle {
    Lit([f32; 3]),
    Curtained([f32; 3]),
    Shuttered,
}

fn draw_window(c: &mut AtlasCanvas, x: i32, y: i32, w: i32, h: i32, style: WinStyle) {
    c.rect(x - 3, y - 3, w + 6, h + 6, [0.14, 0.10, 0.08, 1.0]);
    match style {
        WinStyle::Shuttered => {
            c.rect(x, y, w, h, [0.06, 0.08, 0.13, 1.0]);
            c.rect(x - 8, y, 8, h, [0.18, 0.12, 0.09, 1.0]);
            c.rect(x + w, y, 8, h, [0.18, 0.12, 0.09, 1.0]);
            c.rect(x + w / 2 - 1, y, 2, h, [0.12, 0.09, 0.07, 1.0]);
        }
        WinStyle::Lit(warm) | WinStyle::Curtained(warm) => {
            for py in y..(y + h) {
                let t = (py - y) as f32 / h.max(1) as f32;
                let k = 0.72 + 0.28 * (1.0 - t);
                c.rect(x, py, w, 1, [warm[0] * k, warm[1] * k, warm[2] * k, 1.0]);
            }
            if matches!(style, WinStyle::Curtained(_)) {
                c.rect(x, y, w / 3, h - 4, [0.34, 0.16, 0.18, 0.76]);
                c.rect(x + w - w / 3, y, w / 3, h - 4, [0.34, 0.16, 0.18, 0.76]);
            }
            c.rect(x + w / 2 - 1, y, 2, h, [0.14, 0.09, 0.06, 1.0]);
            c.rect(x, y + h / 2 - 1, w, 2, [0.14, 0.09, 0.06, 1.0]);
        }
    }
    c.rect(x - 5, y + h + 2, w + 10, 4, [0.24, 0.17, 0.12, 1.0]);
}

fn draw_roof_gable(c: &mut AtlasCanvas, ox: i32, oy: i32, w: i32, peak_h: i32, tint: [f32; 3]) {
    for y in 0..peak_h {
        let t = y as f32 / peak_h as f32;
        let half = ((w as f32 * 0.5) * t + 10.0) as i32;
        let cx = ox + w / 2;
        let row = y / 8;
        let shade = if y % 8 == 7 {
            0.55
        } else {
            0.86 + 0.24 * hash(row as u32, 4, 601)
        };
        c.rect(
            cx - half,
            oy + y,
            half * 2,
            1,
            [tint[0] * shade, tint[1] * shade, tint[2] * shade, 1.0],
        );
    }
    // Overhanging dark eave shadow + silver-blue moonlight rim.
    c.rect(ox + 2, oy + peak_h, w - 4, 6, [0.07, 0.06, 0.08, 0.75]);
    c.rect(ox + 4, oy + peak_h - 4, w - 8, 4, [0.30, 0.40, 0.56, 0.65]);
    // Shingle notch accents.
    for row in (12..peak_h - 6).step_by(8) {
        let t = row as f32 / peak_h as f32;
        let half = ((w as f32 * 0.5) * t) as i32;
        let cx = ox + w / 2;
        for sx in (cx - half + 8..cx + half - 8).step_by(18) {
            c.rect(
                sx + (row % 16) / 2,
                oy + row,
                2,
                7,
                [0.08, 0.08, 0.14, 0.42],
            );
        }
    }
}

fn paint_tavern(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    // Brick chimney with cap.
    c.rect(ox + 186, oy + 6, 28, 80, [0.26, 0.18, 0.20, 1.0]);
    c.rect(ox + 182, oy + 4, 36, 7, [0.16, 0.14, 0.18, 1.0]);
    c.circle(
        ox as f32 + 200.0,
        oy as f32 - 2.0,
        9.0,
        [0.42, 0.46, 0.58, 0.22],
    );
    // Lower stone plinth & warm plaster upper facade.
    c.rect(ox + 22, oy + 168, 212, 88, [0.24, 0.23, 0.27, 1.0]);
    c.rect(ox + 16, oy + 82, 224, 92, [0.36, 0.28, 0.22, 1.0]);
    for &bx in &[16, 72, 128, 184, 232] {
        c.rect(ox + bx, oy + 82, 8, 92, [0.15, 0.10, 0.07, 1.0]);
    }
    c.rect(ox + 14, oy + 168, 228, 8, [0.14, 0.09, 0.06, 1.0]);
    draw_roof_gable(c, ox, oy + 10, 256, 76, [0.15, 0.19, 0.34]);
    // Varied upper windows (lit, curtained, shuttered) breaking grid uniformity.
    draw_window(
        c,
        ox + 36,
        oy + 108,
        28,
        36,
        WinStyle::Curtained([1.0, 0.72, 0.28]),
    );
    draw_window(
        c,
        ox + 96,
        oy + 102,
        26,
        40,
        WinStyle::Lit([1.0, 0.76, 0.32]),
    );
    draw_window(c, ox + 150, oy + 108, 28, 34, WinStyle::Shuttered);
    draw_window(
        c,
        ox + 200,
        oy + 106,
        26,
        36,
        WinStyle::Lit([1.0, 0.68, 0.24]),
    );
    // Warm tavern doorway & lower leaded windows.
    c.rect(ox + 106, oy + 190, 44, 66, [0.18, 0.11, 0.07, 1.0]);
    draw_window(
        c,
        ox + 114,
        oy + 198,
        28,
        28,
        WinStyle::Lit([1.0, 0.64, 0.22]),
    );
    draw_window(
        c,
        ox + 40,
        oy + 194,
        42,
        34,
        WinStyle::Curtained([1.0, 0.68, 0.24]),
    );
    draw_window(
        c,
        ox + 174,
        oy + 194,
        40,
        34,
        WinStyle::Lit([1.0, 0.68, 0.24]),
    );
    // Hanging wooden tavern signboard on iron bracket.
    c.rect(ox + 196, oy + 174, 38, 4, [0.10, 0.08, 0.07, 1.0]);
    c.rect(ox + 206, oy + 178, 28, 20, [0.46, 0.24, 0.12, 1.0]);
    c.rect(ox + 206, oy + 178, 28, 2, [0.76, 0.56, 0.28, 1.0]);
    c.circle(
        ox as f32 + 220.0,
        oy as f32 + 189.0,
        5.0,
        [1.0, 0.80, 0.34, 1.0],
    );
}

fn paint_shop(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 18, oy + 88, 188, 168, [0.28, 0.25, 0.30, 1.0]);
    c.rect(ox + 18, oy + 174, 188, 82, [0.21, 0.22, 0.28, 1.0]);
    draw_roof_gable(c, ox, oy + 18, 224, 72, [0.28, 0.15, 0.18]);
    c.rect(ox + 34, oy + 16, 22, 42, [0.24, 0.17, 0.20, 1.0]);
    for &bx in &[18, 108, 198] {
        c.rect(ox + bx, oy + 88, 8, 86, [0.14, 0.09, 0.06, 1.0]);
    }
    draw_window(
        c,
        ox + 42,
        oy + 106,
        44,
        42,
        WinStyle::Curtained([1.0, 0.78, 0.36]),
    );
    draw_window(
        c,
        ox + 134,
        oy + 110,
        40,
        38,
        WinStyle::Lit([0.42, 0.88, 0.96]),
    );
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
    draw_window(
        c,
        ox + 36,
        oy + 200,
        62,
        36,
        WinStyle::Lit([1.0, 0.66, 0.24]),
    );
    draw_window(c, ox + 128, oy + 204, 50, 32, WinStyle::Shuttered);
}

fn paint_boathouse(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    c.rect(ox + 16, oy + 82, 192, 174, [0.22, 0.20, 0.22, 1.0]);
    for y in (84..256).step_by(12) {
        c.rect(ox + 16, oy + y, 192, 2, [0.10, 0.08, 0.09, 1.0]);
    }
    draw_roof_gable(c, ox, oy + 16, 224, 68, [0.14, 0.22, 0.30]);
    draw_window(
        c,
        ox + 88,
        oy + 102,
        48,
        38,
        WinStyle::Curtained([1.0, 0.72, 0.30]),
    );
    // Arched boat slip with warm interior timber pilings, rafters & lit water ripples.
    c.rect(ox + 56, oy + 178, 112, 78, [0.06, 0.08, 0.13, 1.0]);
    c.circle(
        ox as f32 + 112.0,
        oy as f32 + 182.0,
        56.0,
        [0.06, 0.08, 0.13, 1.0],
    );
    // Interior timber beams & rafters catching warm lantern bounce.
    c.rect(ox + 68, oy + 150, 10, 92, [0.18, 0.12, 0.08, 0.92]);
    c.rect(ox + 146, oy + 150, 10, 92, [0.18, 0.12, 0.08, 0.92]);
    c.rect(ox + 62, oy + 164, 100, 6, [0.22, 0.14, 0.09, 0.88]);
    c.rect(ox + 84, oy + 152, 8, 84, [0.14, 0.10, 0.07, 0.75]);
    c.rect(ox + 132, oy + 152, 8, 84, [0.14, 0.10, 0.07, 0.75]);
    // Faint warm glowing interior lamp + water ripples inside the arch.
    c.circle(
        ox as f32 + 112.0,
        oy as f32 + 174.0,
        22.0,
        [1.0, 0.62, 0.20, 0.24],
    );
    c.circle(
        ox as f32 + 112.0,
        oy as f32 + 174.0,
        4.0,
        [1.0, 0.82, 0.42, 0.95],
    );
    c.rect(ox + 58, oy + 224, 108, 30, [0.10, 0.20, 0.30, 0.78]);
    for ry in [229, 236, 244] {
        let rw = 36 + (ry % 3) * 14;
        c.rect(ox + 112 - rw / 2, oy + ry, rw, 2, [0.95, 0.68, 0.30, 0.48]);
    }
    // Lifebuoy on left wall.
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
