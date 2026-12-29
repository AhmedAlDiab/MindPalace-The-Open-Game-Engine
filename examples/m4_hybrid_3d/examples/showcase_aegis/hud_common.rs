//! Shared SDF panel and MSDF text helpers for Aegis Protocol HUD.

use mp_render_2d::{Font, QuadInstance, layout_text_into};
use mp_schema::TextAlign;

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

pub fn panel(
    c: [f32; 2],
    h: [f32; 2],
    r: f32,
    bdr: [f32; 4],
    bw: f32,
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
        12.0,
        [0.0, 4.0],
        0.76,
        9.0,
    ));
    out.push(QuadInstance::sdf_with_layer(
        c,
        h,
        0.0,
        r,
        [0.014, 0.022, 0.046, 0.90],
        bdr,
        bw,
        10.0,
    ));
}
