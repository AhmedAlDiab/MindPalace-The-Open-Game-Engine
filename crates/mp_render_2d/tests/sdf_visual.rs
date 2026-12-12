//! Headless pixel gates for the M7 SDF extensions (ring, arc, shadow, border).
//!
//! Renders tiny 128x128 frames through `HeadlessRenderer` and asserts on
//! readback pixels: ring holes stay clear, arcs cover only their sweep,
//! bordered boxes show both colours, and soft/hard shadows fall outside the
//! shape edge without being clipped at the (padded) quad boundary.

use mp_core::Color;
use mp_render_2d::{HeadlessRenderer, QuadInstance, fit_viewport};

const SIZE: u32 = 128;

fn render(quads: &[QuadInstance]) -> Vec<u8> {
    let mut renderer = HeadlessRenderer::new(SIZE, SIZE).expect("headless renderer");
    renderer.render(
        Color::BLACK,
        quads,
        (SIZE, SIZE),
        mp_render_2d::CameraView {
            x: 64.0,
            y: 64.0,
            zoom: 1.0,
            rotation_rad: 0.0,
        },
        Some(fit_viewport(SIZE, SIZE, 1.0)),
    );
    renderer.read_rgba().expect("readback")
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn is_clear(p: [u8; 4]) -> bool {
    p[0] < 24 && p[1] < 24 && p[2] < 24
}

fn is_red(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] < 70 && p[2] < 70
}

fn is_blue(p: [u8; 4]) -> bool {
    p[2] > 200 && p[0] < 70 && p[1] < 70
}

fn is_white(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] > 200 && p[2] > 200
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

#[test]
fn bordered_rounded_box_shows_fill_and_border() {
    let quad =
        QuadInstance::sdf_with_layer([64.0, 64.0], [40.0, 30.0], 0.0, 10.0, RED, BLUE, 6.0, 0.0);
    let rgba = render(&[quad]);
    assert!(
        is_red(px(&rgba, 64, 64)),
        "centre must be fill: {:?}",
        px(&rgba, 64, 64)
    );
    // 36px right of centre: inside the 6px border band (edge at 40, inner at 34).
    assert!(
        is_blue(px(&rgba, 100, 64)),
        "edge band must be border: {:?}",
        px(&rgba, 100, 64)
    );
    assert!(is_clear(px(&rgba, 8, 8)), "corner stays clear");
}

#[test]
fn ring_has_a_clear_hole() {
    let quad = QuadInstance::ring([64.0, 64.0], 40.0, 28.0, WHITE, 0.0);
    let rgba = render(&[quad]);
    assert!(
        is_clear(px(&rgba, 64, 64)),
        "ring hole must stay clear: {:?}",
        px(&rgba, 64, 64)
    );
    assert!(
        is_white(px(&rgba, 98, 64)),
        "mid-band pixel must be ring colour"
    );
    assert!(
        is_white(px(&rgba, 64, 30)),
        "top band pixel must be ring colour"
    );
    assert!(
        is_clear(px(&rgba, 64 + 46, 64)),
        "outside the ring stays clear"
    );
}

#[test]
fn arc_covers_only_its_sweep() {
    // start 0 (+x, right), sweep PI/2 (toward +y, down): bottom-right quadrant.
    let quad = QuadInstance::arc(
        [64.0, 64.0],
        40.0,
        28.0,
        0.0,
        std::f32::consts::FRAC_PI_2,
        WHITE,
        0.0,
    );
    let rgba = render(&[quad]);
    // 45 degrees at mid radius 34: (64+24, 64+24).
    assert!(
        is_white(px(&rgba, 88, 88)),
        "inside sweep must be covered: {:?}",
        px(&rgba, 88, 88)
    );
    // Opposite quadrant (up-left).
    assert!(
        is_clear(px(&rgba, 40, 40)),
        "outside sweep must stay clear: {:?}",
        px(&rgba, 40, 40)
    );
    // Up-right quadrant (angle -45deg) is also outside the sweep.
    assert!(
        is_clear(px(&rgba, 88, 40)),
        "above the start cap stays clear"
    );
}

#[test]
fn soft_shadow_falls_outside_the_shape_without_clipping() {
    // White box at (60,60) half [20,14]; shadow offset (+14,+10) feather 10,
    // tinted white by the border colour slot (alpha 0.55). Pad = 10+14+2=26,
    // so the padded quad spans x 14..106 — beyond (92,84).
    let quad = QuadInstance::sdf_shadowed(
        [60.0, 60.0],
        [20.0, 14.0],
        0.0,
        4.0,
        RED,
        [1.0, 1.0, 1.0, 0.55],
        0.0,
        10.0,
        [14.0, 10.0],
        0.9,
        0.0,
    );
    let rgba = render(&[quad]);
    assert!(is_red(px(&rgba, 60, 60)), "shape interior stays fill");
    let shadow = px(&rgba, 92, 84);
    assert!(
        !is_clear(shadow) && !is_red(shadow),
        "outside+below the shape must show shadow falloff, got {shadow:?}"
    );
    assert!(
        is_clear(px(&rgba, 10, 10)),
        "far corner stays clear (unclipped padding is finite)"
    );
}

#[test]
fn hard_offset_shadow_with_zero_feather_is_not_clipped() {
    // feather == 0 but strength > 0: padding guard keys on params.w, so the
    // offset silhouette must still render fully.
    let quad = QuadInstance::sdf_shadowed(
        [56.0, 64.0],
        [20.0, 14.0],
        0.0,
        0.0,
        RED,
        [1.0, 1.0, 1.0, 0.5],
        0.0,
        0.0,
        [18.0, 0.0],
        1.0,
        0.0,
    );
    let rgba = render(&[quad]);
    assert!(is_red(px(&rgba, 56, 64)), "shape interior");
    // 10px right of the shape edge (76): inside the shifted silhouette only,
    // so the white 50% shadow over black clear shows as mid grey.
    let p = px(&rgba, 86, 64);
    assert!(
        p[0] > 80 && p[0] < 220,
        "hard shadow silhouette expected right of shape, got {p:?}"
    );
}
