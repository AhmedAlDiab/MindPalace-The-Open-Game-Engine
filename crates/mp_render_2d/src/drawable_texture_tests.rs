//! Unit tests for `DrawableTexture2D`.

use super::*;

#[test]
fn validates_dimensions_and_tracks_dirty_flag() {
    assert!(DrawableTexture2D::new(0, 8).is_none());
    assert!(DrawableTexture2D::new(8, 0).is_none());
    assert!(DrawableTexture2D::new(MAX_DRAWABLE_TEXTURE_DIM + 1, 8).is_none());

    let mut tex = DrawableTexture2D::new(4, 4).expect("valid texture");
    assert_eq!(tex.width(), 4);
    assert_eq!(tex.height(), 4);
    assert!(tex.is_dirty());
    assert_eq!(tex.as_rgba().len(), 4 * 4 * 4);

    tex.mark_clean();
    assert!(!tex.is_dirty());

    tex.set_pixel(99, 99, [255, 0, 0, 255]);
    assert!(!tex.is_dirty());

    tex.set_pixel(1, 2, [10, 20, 30, 255]);
    assert!(tex.is_dirty());
    assert_eq!(tex.get_pixel(1, 2), Some([10, 20, 30, 255]));
    assert_eq!(tex.get_pixel(4, 0), None);
}

#[test]
fn clear_and_fill_rect_clip_safely() {
    let mut tex = DrawableTexture2D::new(4, 4).expect("valid texture");
    tex.clear([1, 2, 3, 255]);
    assert_eq!(tex.get_pixel(0, 0), Some([1, 2, 3, 255]));

    tex.fill_rect(-1, 1, 3, 2, [200, 100, 50, 255]);
    assert_eq!(tex.get_pixel(0, 1), Some([200, 100, 50, 255]));
    assert_eq!(tex.get_pixel(1, 2), Some([200, 100, 50, 255]));
    assert_eq!(tex.get_pixel(2, 1), Some([1, 2, 3, 255]));
    assert_eq!(tex.get_pixel(0, 0), Some([1, 2, 3, 255]));
}

#[test]
fn fill_circle_draws_within_radius_and_clips() {
    let mut tex = DrawableTexture2D::new(5, 5).expect("valid texture");
    tex.mark_clean();
    tex.fill_circle(2, 2, 1, [255, 255, 255, 255]);
    assert!(tex.is_dirty());
    assert_eq!(tex.get_pixel(2, 2), Some([255, 255, 255, 255]));
    assert_eq!(tex.get_pixel(1, 2), Some([255, 255, 255, 255]));
    assert_eq!(tex.get_pixel(0, 0), Some([0, 0, 0, 0]));
}

#[test]
fn blit_rgba_performs_alpha_over_and_bounds_clipping() {
    let mut tex = DrawableTexture2D::new(4, 4).expect("valid texture");
    tex.clear([0, 0, 255, 255]);
    tex.mark_clean();

    let src = [
        255, 0, 0, 128, // semi-transparent red
        0, 255, 0, 0, // fully transparent (no-op)
    ];
    tex.blit_rgba(-1, 0, 2, 1, &src);
    assert!(!tex.is_dirty()); // clipped red & transparent green

    tex.blit_rgba(1, 1, 2, 1, &src);
    assert!(tex.is_dirty());
    let blended = tex.get_pixel(1, 1).expect("in bounds");
    assert!(blended[0] > 100 && blended[2] > 100 && blended[3] == 255);
    assert_eq!(tex.get_pixel(2, 1), Some([0, 0, 255, 255]));
}
