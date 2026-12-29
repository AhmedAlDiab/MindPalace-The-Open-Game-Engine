//! Bottom-center 4-slot skill dock and vector icons for Obsidian Sanctum.

use mp_render_2d::{Font, QuadInstance};
use mp_schema::TextAlign;

use super::hud::{glass_panel, txt};

#[allow(clippy::too_many_arguments)]
pub fn draw_gauge(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    fill: [f32; 4],
    hi: [f32; 4],
    out: &mut Vec<QuadInstance>,
) {
    let cy = y + h * 0.5;
    out.push(QuadInstance::sdf_with_layer(
        [x + w * 0.5, cy],
        [w * 0.5, h * 0.5],
        0.0,
        h * 0.45,
        [0.01, 0.015, 0.03, 0.92],
        [0.24, 0.32, 0.44, 0.55],
        1.0,
        11.0,
    ));
    let fw = (w - 2.0) * frac.clamp(0.05, 1.0);
    out.push(QuadInstance::sdf_with_layer(
        [x + 1.0 + fw * 0.5, cy],
        [fw * 0.5, (h - 2.0) * 0.5],
        0.0,
        (h - 2.0) * 0.42,
        fill,
        fill,
        0.0,
        12.0,
    ));
    let hw = (fw - 4.0).max(2.0);
    out.push(QuadInstance::sdf_with_layer(
        [x + 3.0 + hw * 0.5, y + h * 0.30],
        [hw * 0.5, 1.3],
        0.0,
        1.0,
        hi,
        hi,
        0.0,
        13.0,
    ));
}

pub fn build_skill_bar(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    let (cx, cy) = (640.0, 656.0);
    glass_panel(
        [cx, cy],
        [232.0, 42.0],
        14.0,
        [0.22, 0.48, 0.72, 0.74],
        1.6,
        out,
    );

    let labels = ["1", "2", "3", "4"];
    let accents = [
        [0.22, 0.88, 1.0, 1.0],
        [0.35, 0.68, 1.0, 1.0],
        [1.0, 0.64, 0.20, 1.0],
        [0.52, 0.96, 0.78, 1.0],
    ];
    for i in 0..4 {
        let sx = cx - 180.0 + i as f32 * 76.0;
        let active = i == 0;
        let fill = if active {
            [0.04, 0.14, 0.24, 0.95]
        } else {
            [0.025, 0.038, 0.072, 0.92]
        };
        let bdr = if active {
            accents[i]
        } else {
            [0.28, 0.36, 0.48, 0.75]
        };
        let bw = if active { 2.2 } else { 1.3 };
        out.push(QuadInstance::sdf_with_layer(
            [sx, cy],
            [29.0, 29.0],
            0.0,
            9.0,
            fill,
            bdr,
            bw,
            11.0,
        ));
        draw_skill_icon(i, [sx, cy - 1.0], accents[i], out);
        out.push(QuadInstance::sdf_with_layer(
            [sx + 20.0, cy + 20.0],
            [9.0, 9.0],
            0.0,
            4.0,
            [0.01, 0.015, 0.03, 0.96],
            accents[i],
            1.0,
            14.0,
        ));
        txt(
            font,
            slot,
            labels[i],
            [sx + 20.0, cy + 23.5],
            10.0,
            [1.0; 4],
            TextAlign::Center,
            18.0,
            out,
        );
    }
    out.push(QuadInstance::sdf_with_layer(
        [cx + 148.0, cy],
        [62.0, 24.0],
        0.0,
        10.0,
        [0.03, 0.05, 0.09, 0.90],
        [0.85, 0.62, 0.28, 0.78],
        1.5,
        11.0,
    ));
    txt(
        font,
        slot,
        "SPACE",
        [cx + 148.0, cy - 2.0],
        11.5,
        [1.0, 0.85, 0.48, 1.0],
        TextAlign::Center,
        110.0,
        out,
    );
    txt(
        font,
        slot,
        "DODGE",
        [cx + 148.0, cy + 13.0],
        9.5,
        [0.85, 0.90, 0.98, 0.88],
        TextAlign::Center,
        110.0,
        out,
    );
}

fn draw_skill_icon(idx: usize, c: [f32; 2], col: [f32; 4], out: &mut Vec<QuadInstance>) {
    match idx {
        0 => {
            out.push(QuadInstance::line(
                [c[0] - 11.0, c[1] + 11.0],
                [c[0] + 11.0, c[1] - 11.0],
                3.5,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0] - 10.0, c[1] - 1.0],
                [c[0] + 1.0, c[1] + 10.0],
                2.8,
                [0.95, 0.82, 0.42, 1.0],
                13.0,
            ));
        }
        1 => {
            out.push(QuadInstance::arc(
                c,
                16.0,
                12.0,
                -1.2,
                4.1,
                [0.35, 0.68, 1.0, 0.88],
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0], c[1] - 9.0],
                [c[0], c[1] + 9.0],
                2.4,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0] - 9.0, c[1]],
                [c[0] + 9.0, c[1]],
                2.4,
                col,
                13.0,
            ));
        }
        2 => {
            out.push(QuadInstance::line(
                [c[0] - 9.0, c[1] - 7.0],
                [c[0] + 1.0, c[1]],
                3.0,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0] - 9.0, c[1] + 7.0],
                [c[0] + 1.0, c[1]],
                3.0,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0], c[1] - 7.0],
                [c[0] + 10.0, c[1]],
                3.0,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0], c[1] + 7.0],
                [c[0] + 10.0, c[1]],
                3.0,
                col,
                13.0,
            ));
        }
        _ => {
            out.push(QuadInstance::ring(c, 13.0, 8.5, col, 13.0));
            out.push(QuadInstance::circle(c, 4.5, [0.80, 1.0, 0.94, 0.95]).with_z_layer(13.0));
        }
    }
}
