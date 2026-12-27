use mp_core::Color;
use mp_render_2d::{HeadlessRenderer, QuadInstance, ScissorRect};
#[test]
fn only_none_draws_unclipped() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut q = QuadInstance::circle([32., 32.], 12., [1.; 4]);
    q.set_screen_space(true);
    let mut draw = |clip, instances: &[QuadInstance]| {
        h.render_pass(
            Some(Color::BLACK),
            instances,
            (64, 64),
            Default::default(),
            None,
            clip,
        );
        h.read_rgba().unwrap()
    };
    let clear = draw(None, &[]);
    for clip in [
        ScissorRect::new(0, 0, 1, 0),
        ScissorRect::new(0, 0, 0, 1),
        ScissorRect::default(),
    ] {
        assert!(draw(Some(clip), &[q]) == clear);
    }
    assert!(draw(None, &[q]) != clear);
}

#[test]
fn partial_scissor_clips_pixels_outside_rect_and_preserves_inside() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut q = QuadInstance::sdf(
        [32.0, 32.0],
        [32.0, 32.0],
        0.0,
        0.0,
        [1.0, 0.0, 0.0, 1.0],
        [0.0; 4],
        0.0,
    );
    q.set_screen_space(true);
    let mut draw = |clip: ScissorRect| {
        h.render_pass(
            Some(Color::BLACK),
            &[q],
            (64, 64),
            Default::default(),
            None,
            Some(clip),
        );
        h.read_rgba().unwrap()
    };
    let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    let left_buf = draw(ScissorRect::new(0, 0, 32, 64));
    assert_eq!(px(&left_buf, 16, 32), [255, 0, 0, 255]);
    assert_eq!(px(&left_buf, 48, 32), [0, 0, 0, 255]);

    let right_buf = draw(ScissorRect::new(32, 0, 32, 64));
    assert_eq!(px(&right_buf, 16, 32), [0, 0, 0, 255]);
    assert_eq!(px(&right_buf, 48, 32), [255, 0, 0, 255]);
}
