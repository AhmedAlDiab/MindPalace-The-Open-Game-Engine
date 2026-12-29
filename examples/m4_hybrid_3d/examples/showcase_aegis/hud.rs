//! Projected 3D->2D floating unit plates, 87% HIT callout & top turn strip.

use mp_render_2d::{Font, QuadInstance};
use mp_render_3d::Camera3D;
use mp_schema::TextAlign;

use super::hud_bar::build_command_bar;
use super::hud_common::{panel, txt};
use super::mechs::{RAIDER1_CHEST, RAIDER1_HEAD, RAIDER2_HEAD, VANGUARD_HEAD};

pub fn build_hud(
    font: &Font,
    slot: u32,
    cam: &Camera3D,
    vp: [f32; 2],
    out: &mut Vec<QuadInstance>,
) {
    build_top_strip(font, slot, out);
    build_unit_plates(font, slot, cam, vp, out);
    build_command_bar(font, slot, out);
}

fn build_top_strip(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    let cyan = [0.22, 0.86, 1.0, 0.90];
    let red = [0.95, 0.24, 0.28, 0.85];
    panel(
        [640.0, 38.0],
        [268.0, 22.0],
        8.0,
        [0.28, 0.44, 0.64, 0.72],
        1.4,
        out,
    );
    txt(
        font,
        slot,
        "TURN 04",
        [404.0, 42.5],
        11.5,
        [0.98, 0.78, 0.30, 1.0],
        TextAlign::Left,
        90.0,
        out,
    );
    let pills = [
        ("AEGIS-01", cyan, true),
        ("RAIDER-01", red, false),
        ("RAIDER-02", red, false),
        ("AEGIS-02", [0.36, 0.68, 0.95, 0.8], false),
    ];
    for (i, (label, bdr, active)) in pills.iter().enumerate() {
        let px = 528.0 + i as f32 * 102.0;
        let fill = if *active {
            [0.05, 0.18, 0.28, 0.96]
        } else {
            [0.025, 0.036, 0.064, 0.90]
        };
        let bw = if *active { 1.8 } else { 1.1 };
        out.push(QuadInstance::sdf_with_layer(
            [px, 38.0],
            [45.0, 13.0],
            0.0,
            5.0,
            fill,
            *bdr,
            bw,
            11.0,
        ));
        txt(
            font,
            slot,
            label,
            [px, 42.0],
            9.0,
            [0.96, 0.98, 1.0, 1.0],
            TextAlign::Center,
            86.0,
            out,
        );
    }

    panel(
        [1120.0, 38.0],
        [136.0, 15.0],
        8.0,
        [0.22, 0.76, 0.96, 0.65],
        1.2,
        out,
    );
    txt(
        font,
        slot,
        "ORTHO 3D",
        [1002.0, 42.0],
        9.5,
        [0.44, 0.90, 1.0, 0.96],
        TextAlign::Left,
        85.0,
        out,
    );
    out.push(QuadInstance::circle([1086.0, 38.0], 2.0, cyan).with_z_layer(12.0));
    txt(
        font,
        slot,
        "4X MSAA",
        [1096.0, 42.0],
        9.5,
        [0.92, 0.95, 1.0, 0.92],
        TextAlign::Left,
        80.0,
        out,
    );
    out.push(
        QuadInstance::circle([1180.0, 38.0], 2.0, [0.98, 0.72, 0.28, 0.95]).with_z_layer(12.0),
    );
    txt(
        font,
        slot,
        "CSM",
        [1190.0, 42.0],
        9.5,
        [1.0, 0.78, 0.36, 0.96],
        TextAlign::Left,
        50.0,
        out,
    );
}

fn build_unit_plates(
    font: &Font,
    slot: u32,
    cam: &Camera3D,
    vp: [f32; 2],
    out: &mut Vec<QuadInstance>,
) {
    if let Some(p) = cam.project_to_canvas(vp, VANGUARD_HEAD) {
        draw_unit_plate(
            font,
            slot,
            [p[0] - 18.0, (p[1] - 32.0).max(94.0)],
            "AEGIS-01",
            "2/2 AP",
            1.0,
            1.0,
            [0.20, 0.84, 1.0, 1.0],
            false,
            out,
        );
    }
    if let Some(p) = cam.project_to_canvas(vp, RAIDER1_HEAD) {
        let anchor = [p[0] - 8.0, (p[1] - 42.0).max(96.0)];
        draw_unit_plate(
            font,
            slot,
            anchor,
            "RAIDER-01",
            "TARGET",
            0.62,
            0.25,
            [0.96, 0.24, 0.28, 1.0],
            true,
            out,
        );
        if let Some(chest) = cam.project_to_canvas(vp, RAIDER1_CHEST) {
            let ret = [chest[0] + 18.0, chest[1] - 22.0];
            let bx = chest[0] - 102.0;
            let by = chest[1] + 58.0;
            out.push(QuadInstance::line(
                [ret[0] - 12.0, ret[1] + 8.0],
                [bx + 44.0, by - 14.0],
                1.8,
                [1.0, 0.74, 0.22, 0.92],
                12.0,
            ));
            out.push(QuadInstance::ring(
                ret,
                14.5,
                12.4,
                [1.0, 0.36, 0.22, 0.92],
                12.0,
            ));
            panel(
                [bx, by],
                [48.0, 16.0],
                6.0,
                [1.0, 0.72, 0.20, 0.95],
                1.8,
                out,
            );
            txt(
                font,
                slot,
                "87% HIT",
                [bx, by + 4.5],
                11.5,
                [1.0, 0.88, 0.42, 1.0],
                TextAlign::Center,
                92.0,
                out,
            );
        }
    }
    if let Some(p) = cam.project_to_canvas(vp, RAIDER2_HEAD) {
        draw_unit_plate(
            font,
            slot,
            [p[0] + 28.0, (p[1] - 32.0).max(98.0)],
            "RAIDER-02",
            "HIGH GND",
            1.0,
            0.8,
            [0.96, 0.24, 0.28, 1.0],
            false,
            out,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_unit_plate(
    font: &Font,
    slot: u32,
    c: [f32; 2],
    name: &str,
    tag: &str,
    hp: f32,
    shd: f32,
    accent: [f32; 4],
    targeted: bool,
    out: &mut Vec<QuadInstance>,
) {
    let bdr = if targeted {
        [1.0, 0.72, 0.22, 0.95]
    } else {
        accent
    };
    panel(c, [68.0, 22.0], 6.0, bdr, 1.5, out);
    txt(
        font,
        slot,
        name,
        [c[0] - 60.0, c[1] - 7.0],
        9.0,
        [0.98, 0.98, 1.0, 1.0],
        TextAlign::Left,
        85.0,
        out,
    );
    txt(
        font,
        slot,
        tag,
        [c[0] + 60.0, c[1] - 7.0],
        8.0,
        bdr,
        TextAlign::Right,
        60.0,
        out,
    );
    for i in 0..5 {
        let filled = (i as f32 + 0.5) / 5.0 <= hp;
        let px = c[0] - 48.0 + i as f32 * 24.0;
        let col = if filled {
            accent
        } else {
            [0.08, 0.10, 0.15, 0.9]
        };
        out.push(QuadInstance::sdf_with_layer(
            [px, c[1] + 5.0],
            [10.0, 3.6],
            0.0,
            1.5,
            col,
            [0.0; 4],
            0.0,
            12.0,
        ));
    }
    let sw = 118.0 * shd.clamp(0.05, 1.0);
    out.push(QuadInstance::sdf_with_layer(
        [c[0] - 59.0 + sw * 0.5, c[1] + 13.0],
        [sw * 0.5, 2.0],
        0.0,
        1.0,
        [0.42, 0.92, 1.0, 0.95],
        [0.0; 4],
        0.0,
        12.0,
    ));
}
