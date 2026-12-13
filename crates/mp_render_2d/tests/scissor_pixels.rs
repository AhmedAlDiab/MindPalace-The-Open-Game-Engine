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
