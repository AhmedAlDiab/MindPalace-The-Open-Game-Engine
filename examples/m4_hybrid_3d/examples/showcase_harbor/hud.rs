//! Cozy-RPG HUD for Lantern Harbor (character badge, location pill, 6-slot hotbar).

use mp_render_2d::{Font, QuadInstance, layout_text_into};
use mp_schema::TextAlign;

use super::hud_hotbar::build_hotbar;

pub fn build_hud(font: &Font, font_slot: u32, atlas_slot: u32, out: &mut Vec<QuadInstance>) {
    build_character_card(font, font_slot, out);
    build_location_pill(font, font_slot, out);
    build_hotbar(font, font_slot, atlas_slot, out);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn txt(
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

pub(super) fn wood_card(
    c: [f32; 2],
    h: [f32; 2],
    r: f32,
    border: [f32; 4],
    out: &mut Vec<QuadInstance>,
) {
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
    wood_card([178.0, 62.0], [154.0, 42.0], 12.0, gold, out);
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
        [314.0, 44.0],
        12.0,
        [0.98, 0.78, 0.34, 1.0],
        TextAlign::Right,
        70.0,
        out,
    );
    // Shortened HP/MP bars + clean dark right-side pill badges (zero overlap).
    bar(98.0, 56.0, 148.0, 12.0, 0.92, [0.84, 0.18, 0.22, 1.0], out);
    pill_val(
        font,
        slot,
        "185/200",
        285.0,
        62.0,
        [0.84, 0.28, 0.30, 0.65],
        out,
    );
    bar(98.0, 74.0, 148.0, 10.0, 0.86, [0.14, 0.74, 0.68, 1.0], out);
    pill_val(
        font,
        slot,
        "92/100",
        285.0,
        79.0,
        [0.22, 0.74, 0.68, 0.65],
        out,
    );
}

fn pill_val(
    font: &Font,
    slot: u32,
    label: &str,
    cx: f32,
    cy: f32,
    bdr: [f32; 4],
    out: &mut Vec<QuadInstance>,
) {
    out.push(QuadInstance::sdf_with_layer(
        [cx, cy],
        [31.0, 7.5],
        0.0,
        4.0,
        [0.014, 0.014, 0.022, 0.96],
        bdr,
        1.0,
        11.0,
    ));
    txt(
        font,
        slot,
        label,
        [cx, cy + 3.2],
        8.5,
        [1.0, 0.96, 0.92, 1.0],
        TextAlign::Center,
        58.0,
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
