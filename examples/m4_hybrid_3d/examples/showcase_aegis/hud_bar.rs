//! Bottom tactical command bar and action cards for Aegis Protocol.

use mp_render_2d::{Font, QuadInstance};
use mp_schema::TextAlign;

use super::hud_common::{panel, txt};

pub fn build_command_bar(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    let cy = 656.0;
    panel(
        [640.0, cy],
        [392.0, 44.0],
        12.0,
        [0.22, 0.62, 0.88, 0.78],
        1.6,
        out,
    );

    txt(
        font,
        slot,
        "AEGIS-01",
        [272.0, cy - 16.0],
        15.0,
        [0.96, 0.98, 1.0, 1.0],
        TextAlign::Left,
        150.0,
        out,
    );
    txt(
        font,
        slot,
        "VANGUARD",
        [272.0, cy - 1.0],
        9.5,
        [0.36, 0.86, 1.0, 0.95],
        TextAlign::Left,
        150.0,
        out,
    );
    mini_bar(
        272.0,
        cy + 8.0,
        146.0,
        7.0,
        1.0,
        [0.18, 0.82, 0.56, 1.0],
        out,
    );
    mini_bar(
        272.0,
        cy + 19.0,
        146.0,
        6.0,
        0.82,
        [0.16, 0.78, 1.0, 1.0],
        out,
    );
    txt(
        font,
        slot,
        "AP",
        [440.0, cy - 14.0],
        9.5,
        [0.98, 0.78, 0.30, 1.0],
        TextAlign::Center,
        36.0,
        out,
    );
    for i in 0..2 {
        out.push(QuadInstance::sdf_with_layer(
            [440.0, cy + 2.0 + i as f32 * 14.0],
            [10.0, 4.5],
            0.0,
            2.0,
            [0.24, 0.92, 1.0, 1.0],
            [0.90, 0.99, 1.0, 0.9],
            1.0,
            12.0,
        ));
    }

    let cards = [
        ("1", "RAIL SHOT", "87% HIT", [0.22, 0.90, 1.0, 1.0], true),
        ("2", "OVERCHARGE", "1 AP", [1.0, 0.70, 0.22, 1.0], false),
        ("3", "SHIELD WALL", "1 AP", [0.38, 0.78, 1.0, 1.0], false),
        ("4", "OVERWATCH", "2 AP", [0.56, 0.96, 0.72, 1.0], false),
    ];
    for (i, (key, title, sub, acc, active)) in cards.into_iter().enumerate() {
        let cx = 536.0 + i as f32 * 140.0;
        let fill = if active {
            [0.05, 0.17, 0.28, 0.96]
        } else {
            [0.024, 0.036, 0.068, 0.92]
        };
        let bdr = if active {
            acc
        } else {
            [0.28, 0.38, 0.52, 0.76]
        };
        let bw = if active { 2.2 } else { 1.2 };
        out.push(QuadInstance::sdf_with_layer(
            [cx, cy],
            [62.0, 30.0],
            0.0,
            8.0,
            fill,
            bdr,
            bw,
            11.0,
        ));
        draw_card_icon(i, [cx - 38.0, cy], acc, out);
        out.push(QuadInstance::sdf_with_layer(
            [cx - 48.0, cy - 20.0],
            [8.0, 8.0],
            0.0,
            3.0,
            [0.01, 0.02, 0.04, 0.95],
            acc,
            1.0,
            13.0,
        ));
        txt(
            font,
            slot,
            key,
            [cx - 48.0, cy - 16.5],
            8.5,
            [1.0; 4],
            TextAlign::Center,
            16.0,
            out,
        );
        txt(
            font,
            slot,
            title,
            [cx + 12.0, cy - 2.0],
            9.5,
            [0.96, 0.98, 1.0, 1.0],
            TextAlign::Center,
            86.0,
            out,
        );
        txt(
            font,
            slot,
            sub,
            [cx + 12.0, cy + 14.0],
            8.5,
            acc,
            TextAlign::Center,
            82.0,
            out,
        );
    }
}

fn mini_bar(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    fill: [f32; 4],
    out: &mut Vec<QuadInstance>,
) {
    out.push(QuadInstance::sdf_with_layer(
        [x + w * 0.5, y + h * 0.5],
        [w * 0.5, h * 0.5],
        0.0,
        h * 0.4,
        [0.02, 0.03, 0.05, 0.92],
        [0.24, 0.34, 0.48, 0.6],
        1.0,
        11.0,
    ));
    let fw = (w - 2.0) * frac;
    out.push(QuadInstance::sdf_with_layer(
        [x + 1.0 + fw * 0.5, y + h * 0.5],
        [fw * 0.5, (h - 2.0) * 0.5],
        0.0,
        (h - 2.0) * 0.4,
        fill,
        fill,
        0.0,
        12.0,
    ));
}

fn draw_card_icon(idx: usize, c: [f32; 2], col: [f32; 4], out: &mut Vec<QuadInstance>) {
    match idx {
        0 => {
            out.push(QuadInstance::ring(c, 11.0, 8.0, col, 13.0));
            out.push(QuadInstance::line(
                [c[0] - 13.0, c[1]],
                [c[0] + 13.0, c[1]],
                1.8,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0], c[1] - 13.0],
                [c[0], c[1] + 13.0],
                1.8,
                col,
                13.0,
            ));
        }
        1 => {
            out.push(QuadInstance::line(
                [c[0] + 4.0, c[1] - 11.0],
                [c[0] - 5.0, c[1] + 1.0],
                3.0,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0] - 5.0, c[1] + 1.0],
                [c[0] + 5.0, c[1] + 1.0],
                3.0,
                col,
                13.0,
            ));
            out.push(QuadInstance::line(
                [c[0] + 5.0, c[1] + 1.0],
                [c[0] - 4.0, c[1] + 11.0],
                3.0,
                col,
                13.0,
            ));
        }
        2 => {
            out.push(QuadInstance::sdf_with_layer(
                c,
                [9.0, 11.0],
                0.0,
                3.0,
                [0.06, 0.16, 0.24, 0.9],
                col,
                2.2,
                13.0,
            ));
        }
        _ => {
            out.push(QuadInstance::arc(c, 11.0, 8.0, -2.6, 2.1, col, 13.0));
            out.push(QuadInstance::circle(c, 3.5, col).with_z_layer(13.0));
        }
    }
}
