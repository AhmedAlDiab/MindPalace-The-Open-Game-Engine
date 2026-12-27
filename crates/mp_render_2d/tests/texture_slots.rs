//! Regression tests for sparse-safe texture slot registration, retention,
//! and rendering without fabricating gap textures or dropping live high slots.

use mp_core::Color;
use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance, Texture2D};

fn solid_texture(headless: &mut HeadlessRenderer, rgba: [u8; 4]) -> Texture2D {
    Texture2D::from_rgba8(headless.backend_mut(), 1, 1, &rgba, true, "slot-test").unwrap()
}

fn pixel(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[test]
fn sparse_register_and_retain_keeps_high_slots_and_skips_gaps() {
    let mut headless = HeadlessRenderer::new(12, 4).unwrap();
    let red = solid_texture(&mut headless, [255, 0, 0, 255]);
    let green = solid_texture(&mut headless, [0, 255, 0, 255]);
    let blue = solid_texture(&mut headless, [0, 0, 255, 255]);

    headless.register_texture_at(1, red.id).unwrap();
    headless.register_texture_at(2, green.id).unwrap();
    headless.register_texture_at(3, blue.id).unwrap();

    // Drop middle slot 2 while retaining slots 1 and 3.
    let (backend, r2d) = headless.split_backend_and_renderer();
    r2d.retain_texture_slots(backend, |slot| slot == 1 || slot == 3);
    assert!(headless.renderer().has_texture(0));
    assert!(headless.renderer().has_texture(1));
    assert!(!headless.renderer().has_texture(2));
    assert!(headless.renderer().has_texture(3));

    // Render 3 quads in a 12x4 target: slot 1 at x=0..4, slot 2 at x=4..8, slot 3 at x=8..12.
    let quads = [
        QuadInstance::sprite(
            [2.0, 2.0],
            [4.0, 4.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
            1,
            0.0,
        ),
        QuadInstance::sprite(
            [6.0, 2.0],
            [4.0, 4.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
            2,
            0.0,
        ),
        QuadInstance::sprite(
            [10.0, 2.0],
            [4.0, 4.0],
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
            3,
            0.0,
        ),
    ];
    headless.render(
        Color::BLACK,
        &quads,
        (12, 4),
        CameraView::centered_on((12, 4)),
        None,
    );
    let out = headless.read_rgba().unwrap();

    assert_eq!(pixel(&out, 12, 2, 2), [255, 0, 0, 255]);
    assert_eq!(
        pixel(&out, 12, 6, 2),
        [0, 0, 0, 255],
        "removed gap slot 2 must be skipped"
    );
    assert_eq!(pixel(&out, 12, 10, 2), [0, 0, 255, 255]);
}

#[test]
fn reused_slot_rebinds_pixels_and_empty_retention_keeps_only_white() {
    let mut headless = HeadlessRenderer::new(4, 4).unwrap();
    let red = solid_texture(&mut headless, [255, 0, 0, 255]);
    let blue = solid_texture(&mut headless, [0, 0, 255, 255]);
    let quad = QuadInstance::sprite(
        [2.0, 2.0],
        [4.0, 4.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [1.0; 4],
        2,
        0.0,
    );
    headless.register_texture_at(7, red.id).unwrap();
    for (texture, expected) in [(&red, [255, 0, 0, 255]), (&blue, [0, 0, 255, 255])] {
        headless.register_texture_at(2, texture.id).unwrap();
        let (backend, r2d) = headless.split_backend_and_renderer();
        r2d.retain_texture_slots(backend, |id| id == 2);
        assert!(!headless.renderer().has_texture(7));
        headless.render(
            Color::BLACK,
            std::slice::from_ref(&quad),
            (4, 4),
            CameraView::centered_on((4, 4)),
            None,
        );
        assert_eq!(pixel(&headless.read_rgba().unwrap(), 4, 2, 2), expected);
    }
    let (backend, r2d) = headless.split_backend_and_renderer();
    r2d.retain_texture_slots(backend, |_| false);
    assert!(headless.renderer().has_texture(0));
    assert!(!headless.renderer().has_texture(2));
}

#[test]
fn register_texture_at_leaves_gaps_empty_and_protects_slot_zero() {
    let mut headless = HeadlessRenderer::new(8, 8).unwrap();
    let red = solid_texture(&mut headless, [255, 0, 0, 255]);

    // Slot 0 white texture cannot be overwritten.
    assert_eq!(headless.register_texture_at(0, red.id).unwrap(), None);
    assert!(headless.renderer().has_texture(0));

    // Registering at sparse slot 5 must leave slots 1..=4 unregistered.
    assert_eq!(headless.register_texture_at(5, red.id).unwrap(), None);
    for gap in 1..=4 {
        assert!(
            !headless.renderer().has_texture(gap),
            "gap slot {gap} must stay absent"
        );
    }
    assert!(headless.renderer().has_texture(5));

    let next = headless.register_texture(red.id).unwrap();
    assert_eq!(
        next, 6,
        "monotonic register_texture must advance past sparse slot 5"
    );

    // Slot 0 must still render white for untextured SDF quads.
    let quads = [QuadInstance::sprite(
        [4.0, 4.0],
        [8.0, 8.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [1.0; 4],
        0,
        0.0,
    )];
    headless.render(
        Color::BLACK,
        &quads,
        (8, 8),
        CameraView::centered_on((8, 8)),
        None,
    );
    let out = headless.read_rgba().unwrap();
    assert_eq!(pixel(&out, 8, 4, 4), [255, 255, 255, 255]);
}
