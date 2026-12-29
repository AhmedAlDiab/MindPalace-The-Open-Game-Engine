//! Cozy-RPG HUD for Lantern Harbor (character badge, location pill, 6-slot hotbar).

use mp_render_2d::{Font, QuadInstance, layout_text_into};
use mp_schema::TextAlign;

use super::atlas_props::UV_ITEMS;

pub fn build_hud(font: &Font, font_slot: u32, atlas_slot: u32, out: &mut Vec<QuadInstance>) {
    build_character_card(font, font_slot, out);
    build_location_pill(font, font_slot, out);
    build_hotbar(font, font_slot, atlas_slot, out);
}

#[allow(clippy::too_many_arguments)]
fn txt(
    font: &Font,
    slot: u32,
    s: &str,
    pos: [f32; 2],
    size: f32,
    col: [f32; 4],
    align: TextAlign,
    max_w: f32,
    out: &mut Vec<QuadInstance>,
) {
    let start = out.len();
    layout_text_into(
        &font.meta,
        slot,
        s,
        pos,
        size,
        col,
        1.0,
        Some(max_w),
        align,
        out,
    );
    for q in &mut out[start..] {
        *q = q.with_z_layer(16.0);
    }
}

fn wood_card(c: [f32; 2], h: [f32; 2], r: f32, border: [f32; 4], out: &mut Vec<QuadInstance>) {
    out.push(QuadInstance::sdf_shadowed(
        c,
        h,
        0.0,
        r,
        [0.0; 4],
        [0.0, 0.0, 0.0, 0.68],
        0.0,
        14.0,
        [0.0, 5.0],
        0.78,
        9.0,
    ));
    out.push(QuadInstance::sdf_with_layer(
        c,
        h,
        0.0,
        r,
        [0.028, 0.022, 0.026, 0.90],
        border,
        1.8,
        10.0,
    ));
}

fn build_character_card(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    let gold = [0.84, 0.64, 0.28, 0.85];
    wood_card([168.0, 62.0], [144.0, 42.0], 12.0, gold, out);
    // Warm portrait medallion.
    out.push(QuadInstance::sdf_with_layer(
        [62.0, 62.0],
        [26.0, 26.0],
        0.0,
        26.0,
        [0.08, 0.16, 0.22, 1.0],
        gold,
        2.0,
        11.0,
    ));
    out.push(QuadInstance::circle([62.0, 57.0], 10.0, [0.92, 0.76, 0.62, 1.0]).with_z_layer(12.0));
    out.push(QuadInstance::sdf_with_layer(
        [62.0, 48.0],
        [15.0, 5.0],
        0.0,
        4.0,
        [0.16, 0.22, 0.34, 1.0],
        gold,
        0.8,
        13.0,
    ));
    out.push(QuadInstance::sdf_with_layer(
        [62.0, 72.0],
        [13.0, 7.0],
        0.0,
        4.0,
        [0.78, 0.18, 0.22, 1.0],
        [0.0; 4],
        0.0,
        12.0,
    ));
    txt(
        font,
        slot,
        "LYRA",
        [98.0, 44.0],
        16.0,
        [1.0, 0.96, 0.88, 1.0],
        TextAlign::Left,
        120.0,
        out,
    );
    txt(
        font,
        slot,
        "LV 12",
        [296.0, 44.0],
        12.0,
        [0.98, 0.78, 0.34, 1.0],
        TextAlign::Right,
        70.0,
        out,
    );
    bar(98.0, 56.0, 196.0, 12.0, 0.92, [0.84, 0.18, 0.22, 1.0], out);
    txt(
        font,
        slot,
        "185/200",
        [288.0, 66.0],
        9.0,
        [1.0, 0.94, 0.92, 0.96],
        TextAlign::Right,
        80.0,
        out,
    );
    bar(98.0, 74.0, 196.0, 10.0, 0.86, [0.14, 0.74, 0.68, 1.0], out);
    txt(
        font,
        slot,
        "92/100",
        [288.0, 83.0],
        8.5,
        [0.92, 1.0, 0.98, 0.95],
        TextAlign::Right,
        80.0,
        out,
    );
}

fn bar(x: f32, y: f32, w: f32, h: f32, frac: f32, col: [f32; 4], out: &mut Vec<QuadInstance>) {
    out.push(QuadInstance::sdf_with_layer(
        [x + w * 0.5, y + h * 0.5],
        [w * 0.5, h * 0.5],
        0.0,
        h * 0.45,
        [0.015, 0.015, 0.022, 0.92],
        [0.36, 0.28, 0.20, 0.7],
        1.0,
        11.0,
    ));
    let fw = (w - 2.0) * frac.clamp(0.05, 1.0);
    out.push(QuadInstance::sdf_with_layer(
        [x + 1.0 + fw * 0.5, y + h * 0.5],
        [fw * 0.5, (h - 2.0) * 0.5],
        0.0,
        (h - 2.0) * 0.42,
        col,
        col,
        0.0,
        12.0,
    ));
}

fn build_location_pill(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    let gold = [0.84, 0.64, 0.28, 0.82];
    wood_card([1114.0, 44.0], [142.0, 24.0], 12.0, gold, out);
    txt(
        font,
        slot,
        "LANTERN HARBOR",
        [990.0, 49.0],
        12.0,
        [1.0, 0.92, 0.78, 1.0],
        TextAlign::Left,
        185.0,
        out,
    );
    out.push(QuadInstance::circle([1172.0, 44.0], 2.5, [1.0, 0.66, 0.22, 0.95]).with_z_layer(12.0));
    txt(
        font,
        slot,
        "DUSK",
        [1186.0, 49.0],
        11.5,
        [0.98, 0.68, 0.36, 1.0],
        TextAlign::Left,
        70.0,
        out,
    );

    wood_card(
        [1178.0, 86.0],
        [78.0, 15.0],
        12.0,
        [0.90, 0.72, 0.26, 0.78],
        out,
    );
    out.push(QuadInstance::circle([1120.0, 86.0], 7.0, [0.98, 0.76, 0.22, 1.0]).with_z_layer(12.0));
    txt(
        font,
        slot,
        "1,480 G",
        [1240.0, 90.5],
        12.0,
        [1.0, 0.88, 0.48, 1.0],
        TextAlign::Right,
        110.0,
        out,
    );
}

fn build_hotbar(font: &Font, fslot: u32, aslot: u32, out: &mut Vec<QuadInstance>) {
    let (cx, cy) = (640.0, 654.0);
    wood_card([cx, cy], [244.0, 42.0], 14.0, [0.78, 0.58, 0.26, 0.82], out);
    wood_card(
        [cx, cy - 58.0],
        [92.0, 12.0],
        8.0,
        [0.95, 0.72, 0.28, 0.72],
        out,
    );
    txt(
        font,
        fslot,
        "BRASS LANTERN",
        [cx, cy - 53.5],
        10.5,
        [1.0, 0.90, 0.62, 1.0],
        TextAlign::Center,
        175.0,
        out,
    );

    for (i, &iuv) in UV_ITEMS.iter().enumerate() {
        let sx = cx - 195.0 + i as f32 * 78.0;
        let active = i == 0;
        let fill = if active {
            [0.16, 0.11, 0.06, 0.96]
        } else {
            [0.045, 0.036, 0.042, 0.92]
        };
        let bdr = if active {
            [1.0, 0.78, 0.28, 1.0]
        } else {
            [0.44, 0.34, 0.24, 0.78]
        };
        out.push(QuadInstance::sdf_with_layer(
            [sx, cy],
            [31.0, 31.0],
            0.0,
            8.0,
            fill,
            bdr,
            if active { 2.4 } else { 1.3 },
            11.0,
        ));
        out.push(QuadInstance::sprite(
            [sx, cy - 2.0],
            [46.0, 46.0],
            0.0,
            iuv,
            [1.0; 4],
            aslot,
            13.0,
        ));
        let key = (b'1' + i as u8) as char;
        let kstr = key.to_string();
        txt(
            font,
            fslot,
            &kstr,
            [sx + 21.0, cy + 25.0],
            10.0,
            [1.0, 0.92, 0.74, 0.96],
            TextAlign::Center,
            20.0,
            out,
        );
    }
}
