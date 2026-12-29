//! Hero plate, objective card, and shared SDF panel helpers for Obsidian Sanctum.

use mp_render_2d::{Font, QuadInstance, layout_text_into};
use mp_schema::TextAlign;

use super::hud_skills::{build_skill_bar, draw_gauge};

pub fn build_hud(font: &Font, font_slot: u32, out: &mut Vec<QuadInstance>) {
    build_hero_panel(font, font_slot, out);
    build_objective_panel(font, font_slot, out);
    build_skill_bar(font, font_slot, out);
}

#[allow(clippy::too_many_arguments)]
pub fn txt(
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

pub fn glass_panel(
    center: [f32; 2],
    half: [f32; 2],
    radius: f32,
    border: [f32; 4],
    border_w: f32,
    out: &mut Vec<QuadInstance>,
) {
    out.push(QuadInstance::sdf_shadowed(
        center,
        half,
        0.0,
        radius,
        [0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.65],
        0.0,
        14.0,
        [0.0, 6.0],
        0.75,
        9.0,
    ));
    out.push(QuadInstance::sdf_with_layer(
        center,
        half,
        0.0,
        radius,
        [0.012, 0.020, 0.044, 0.90],
        border,
        border_w,
        10.0,
    ));
}

fn build_hero_panel(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    glass_panel(
        [192.0, 74.0],
        [168.0, 52.0],
        12.0,
        [0.16, 0.68, 0.94, 0.80],
        1.8,
        out,
    );
    let gold = [0.95, 0.82, 0.45, 0.95];
    out.push(QuadInstance::sdf_with_layer(
        [64.0, 74.0],
        [26.0, 26.0],
        0.0,
        10.0,
        [0.05, 0.09, 0.16, 0.96],
        [0.85, 0.65, 0.25, 0.92],
        2.0,
        11.0,
    ));
    out.push(QuadInstance::sdf_with_layer(
        [64.0, 74.0],
        [10.0, 14.0],
        0.0,
        2.0,
        [0.20, 0.85, 1.0, 0.90],
        [0.90, 0.98, 1.0, 0.8],
        1.0,
        12.0,
    ));
    out.push(QuadInstance::line(
        [64.0, 56.0],
        [64.0, 92.0],
        2.0,
        gold,
        13.0,
    ));
    out.push(QuadInstance::line(
        [52.0, 72.0],
        [76.0, 72.0],
        2.0,
        gold,
        13.0,
    ));

    let w = [0.96, 0.98, 1.0, 1.0];
    txt(
        font,
        slot,
        "SIR ALDRIC",
        [102.0, 48.0],
        17.0,
        w,
        TextAlign::Left,
        180.0,
        out,
    );
    txt(
        font,
        slot,
        "LV 18",
        [342.0, 48.0],
        13.0,
        [0.95, 0.72, 0.28, 1.0],
        TextAlign::Right,
        80.0,
        out,
    );
    // Shortened HP bar + clean dark right-aligned pill badge so text never overlaps.
    draw_gauge(
        102.0,
        62.0,
        166.0,
        13.0,
        0.87,
        [0.85, 0.12, 0.16, 1.0],
        [1.0, 0.36, 0.32, 0.65],
        out,
    );
    out.push(QuadInstance::sdf_with_layer(
        [309.0, 68.5],
        [34.0, 8.5],
        0.0,
        4.5,
        [0.015, 0.022, 0.044, 0.96],
        [0.85, 0.26, 0.28, 0.62],
        1.0,
        11.0,
    ));
    txt(
        font,
        slot,
        "420/480",
        [309.0, 72.0],
        9.0,
        [1.0, 0.94, 0.94, 1.0],
        TextAlign::Center,
        64.0,
        out,
    );
    draw_gauge(
        102.0,
        82.0,
        241.0,
        9.0,
        0.74,
        [0.10, 0.72, 0.44, 1.0],
        [0.40, 0.98, 0.70, 0.55],
        out,
    );
    draw_gauge(
        102.0,
        97.0,
        241.0,
        9.0,
        0.64,
        [0.06, 0.68, 0.95, 1.0],
        [0.48, 0.95, 1.0, 0.65],
        out,
    );
}

fn build_objective_panel(font: &Font, slot: u32, out: &mut Vec<QuadInstance>) {
    glass_panel(
        [1086.0, 56.0],
        [170.0, 34.0],
        10.0,
        [0.82, 0.62, 0.26, 0.76],
        1.5,
        out,
    );
    txt(
        font,
        slot,
        "OBJECTIVE",
        [936.0, 44.0],
        11.0,
        [0.98, 0.72, 0.28, 1.0],
        TextAlign::Left,
        280.0,
        out,
    );
    txt(
        font,
        slot,
        "RECLAIM THE OBELISK",
        [936.0, 69.0],
        14.0,
        [0.94, 0.96, 1.0, 1.0],
        TextAlign::Left,
        300.0,
        out,
    );
    out.push(QuadInstance::sdf_with_layer(
        [1102.0, 110.0],
        [154.0, 14.0],
        0.0,
        12.0,
        [0.015, 0.03, 0.06, 0.88],
        [0.18, 0.68, 0.92, 0.62],
        1.2,
        10.0,
    ));
    txt(
        font,
        slot,
        "4X MSAA",
        [972.0, 114.0],
        10.5,
        [0.42, 0.90, 1.0, 0.96],
        TextAlign::Left,
        100.0,
        out,
    );
    out.push(
        QuadInstance::circle([1066.0, 110.0], 2.2, [0.42, 0.90, 1.0, 0.85]).with_z_layer(12.0),
    );
    txt(
        font,
        slot,
        "CSM",
        [1080.0, 114.0],
        10.5,
        [0.92, 0.95, 1.0, 0.92],
        TextAlign::Left,
        60.0,
        out,
    );
    out.push(
        QuadInstance::circle([1130.0, 110.0], 2.2, [0.98, 0.68, 0.26, 0.90]).with_z_layer(12.0),
    );
    txt(
        font,
        slot,
        "12 LIGHTS",
        [1144.0, 114.0],
        10.5,
        [1.0, 0.74, 0.34, 0.96],
        TextAlign::Left,
        110.0,
        out,
    );
}
