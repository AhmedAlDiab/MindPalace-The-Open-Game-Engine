//! Procedural lighthouse and hero traveler (Lyra) sprites for Lantern Harbor.

use super::canvas::AtlasCanvas;

pub fn paint_lighthouse(c: &mut AtlasCanvas, ox: i32, oy: i32) {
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
    c.rect(cx - 22, oy + 38, 44, 6, [0.14, 0.14, 0.18, 1.0]);
    c.rect(cx - 14, oy + 16, 28, 22, [1.0, 0.86, 0.42, 1.0]);
    c.circle(cx as f32, oy as f32 + 16.0, 16.0, [0.18, 0.20, 0.28, 1.0]);
    c.rect(cx - 2, oy, 4, 8, [0.24, 0.26, 0.34, 1.0]);
}

pub fn paint_traveler(c: &mut AtlasCanvas, ox: i32, oy: i32) {
    let cx = ox as f32 + 96.0;
    let fy = oy as f32;
    // Shaded 3/4 stance boots.
    c.rect(ox + 74, oy + 210, 15, 32, [0.14, 0.10, 0.08, 1.0]);
    c.rect(ox + 100, oy + 206, 16, 36, [0.18, 0.12, 0.09, 1.0]);
    // Layered teal traveler cloak with soft vertical fold shading & golden lantern rim.
    for y in 92..216i32 {
        let t = (y - 92) as f32 / 124.0;
        let hw = 20.0 + t * 30.0;
        let shift = -4.0 * t;
        let fold = ((y as f32 * 0.22).sin() * 0.035) + (1.0 - t) * 0.05;
        let x0 = (cx - hw + shift) as i32;
        c.rect(
            x0,
            oy + y,
            (hw * 2.0) as i32,
            1,
            [0.07 + fold * 0.2, 0.24 + fold, 0.34 + fold, 1.0],
        );
        c.rect(x0, oy + y, 8, 1, [0.04, 0.14, 0.22, 0.65]);
        c.rect(
            (cx + hw + shift - 7.0) as i32,
            oy + y,
            7,
            1,
            [0.98, 0.74, 0.30, 0.72],
        );
    }
    // Gold hem & leather satchel strap.
    c.rect(ox + 42, oy + 210, 100, 6, [0.85, 0.64, 0.24, 1.0]);
    c.line(
        [cx - 18.0, fy + 106.0],
        [cx + 22.0, fy + 168.0],
        7.0,
        [0.38, 0.21, 0.11, 1.0],
    );
    c.rect(ox + 108, oy + 158, 22, 22, [0.46, 0.26, 0.12, 1.0]);
    // Flowing crimson scarf trailing behind Lyra.
    c.ellipse(cx, fy + 100.0, 26.0, 11.0, [0.78, 0.16, 0.20, 1.0]);
    c.line(
        [cx - 14.0, fy + 102.0],
        [cx - 56.0, fy + 122.0],
        11.0,
        [0.72, 0.14, 0.18, 1.0],
    );
    c.line(
        [cx - 56.0, fy + 122.0],
        [cx - 72.0, fy + 114.0],
        8.0,
        [0.84, 0.22, 0.24, 1.0],
    );
    // 3/4 head, hair tucked behind & wide-brimmed traveler hat catching lantern light.
    c.circle(cx - 12.0, fy + 78.0, 10.0, [0.16, 0.12, 0.14, 1.0]);
    c.circle(cx + 2.0, fy + 76.0, 17.5, [0.92, 0.76, 0.62, 1.0]);
    c.circle(cx + 9.0, fy + 74.0, 2.5, [0.10, 0.10, 0.14, 1.0]);
    c.ellipse(cx + 2.0, fy + 62.0, 42.0, 10.0, [0.12, 0.16, 0.24, 1.0]);
    c.ellipse(cx + 2.0, fy + 48.0, 24.0, 18.0, [0.16, 0.22, 0.32, 1.0]);
    c.ellipse(cx + 18.0, fy + 50.0, 9.0, 12.0, [1.0, 0.76, 0.32, 0.45]);
    c.rect(ox + 74, oy + 54, 48, 5, [0.85, 0.64, 0.24, 1.0]);
    // Forward raised arm & brass lantern held ahead to light the pier planks.
    c.line(
        [cx + 16.0, fy + 132.0],
        [cx + 50.0, fy + 118.0],
        9.0,
        [0.09, 0.26, 0.36, 1.0],
    );
    c.line(
        [cx + 48.0, fy + 120.0],
        [cx + 72.0, fy + 94.0],
        6.0,
        [0.32, 0.20, 0.11, 1.0],
    );
    c.circle(cx + 78.0, fy + 106.0, 14.0, [1.0, 0.76, 0.28, 1.0]);
    c.circle(cx + 78.0, fy + 106.0, 7.5, [1.0, 0.96, 0.72, 1.0]);
}
