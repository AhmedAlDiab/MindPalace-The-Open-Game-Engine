//! Pixel-level regression tests for exact `frame_uv` sampling and nine-slice
//! edge alignment without half-texel crop or neighbor bleed.

use std::collections::BTreeMap;

use mp_core::Color;
use mp_render_2d::{
    CameraView, HeadlessRenderer, QuadInstance, Texture2D, frame_uv, nine_slice_insets,
};
use mp_schema::assets::{AtlasFrame, AtlasMeta};

fn write_pixel(buf: &mut [u8], width: u32, x: u32, y: u32, rgba: [u8; 4]) {
    let idx = ((y * width + x) * 4) as usize;
    buf[idx..idx + 4].copy_from_slice(&rgba);
}

fn read_pixel(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[test]
fn one_to_one_sprites_16px_and_8px_sample_exact_texels_without_crop() {
    let atlas_w = 32u32;
    let atlas_h = 32u32;
    let mut pixels = vec![0u8; (atlas_w * atlas_h * 4) as usize];

    // 16x16 frame at (2, 2): green outer 1px border, blue interior, red center (7, 7).
    let border_16 = [0, 255, 0, 255];
    let interior_16 = [0, 0, 255, 255];
    let marker_16 = [255, 0, 0, 255];
    for y in 0..16 {
        for x in 0..16 {
            let color = if x == 0 || y == 0 || x == 15 || y == 15 {
                border_16
            } else if x == 7 && y == 7 {
                marker_16
            } else {
                interior_16
            };
            write_pixel(&mut pixels, atlas_w, 2 + x, 2 + y, color);
        }
    }

    // 8x8 frame at (20, 2): yellow outer 1px border, cyan interior, magenta center (3, 3).
    let border_8 = [255, 255, 0, 255];
    let interior_8 = [0, 255, 255, 255];
    let marker_8 = [255, 0, 255, 255];
    for y in 0..8 {
        for x in 0..8 {
            let color = if x == 0 || y == 0 || x == 7 || y == 7 {
                border_8
            } else if x == 3 && y == 3 {
                marker_8
            } else {
                interior_8
            };
            write_pixel(&mut pixels, atlas_w, 20 + x, 2 + y, color);
        }
    }

    let mut frames = BTreeMap::new();
    frames.insert("f16".to_owned(), AtlasFrame::new(2, 2, 16, 16));
    frames.insert("f8".to_owned(), AtlasFrame::new(20, 2, 8, 8));
    let meta = AtlasMeta {
        version: 1,
        image: "test.rgba".to_owned(),
        width: atlas_w,
        height: atlas_h,
        frames,
        filter: Default::default(),
    };

    let mut headless = HeadlessRenderer::new(32, 32).unwrap();
    let tex = Texture2D::from_rgba8(
        headless.backend_mut(),
        atlas_w,
        atlas_h,
        &pixels,
        true,
        "atlas-uv-test",
    )
    .unwrap();
    let slot = headless.register_texture(tex.id).unwrap();

    // Render 16x16 at (0..16, 0..16 -> center [8, 8]) and 8x8 at (20..28, 0..8 -> center [24, 4])
    // in a 32x32 y-down canvas centered at (16, 16).
    let uv16 = frame_uv(&meta, "f16").unwrap();
    let uv8 = frame_uv(&meta, "f8").unwrap();
    let quads = [
        QuadInstance::sprite([8.0, 8.0], [16.0, 16.0], 0.0, uv16, [1.0; 4], slot, 0.0),
        QuadInstance::sprite([24.0, 4.0], [8.0, 8.0], 0.0, uv8, [1.0; 4], slot, 0.0),
    ];
    headless.render(
        Color::BLACK,
        &quads,
        (32, 32),
        CameraView::centered_on((32, 32)),
        None,
    );
    let out = headless.read_rgba().unwrap();

    assert_eq!(
        read_pixel(&out, 32, 0, 0),
        border_16,
        "16px top-left border cropped/shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 15, 15),
        border_16,
        "16px bottom-right border cropped/shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 1, 1),
        interior_16,
        "16px interior shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 7, 7),
        marker_16,
        "16px center marker shifted"
    );

    // 8x8 quad at center (+8, +12) occupies x in 20..28, y in 0..8.
    assert_eq!(
        read_pixel(&out, 32, 20, 0),
        border_8,
        "8px top-left border cropped/shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 27, 7),
        border_8,
        "8px bottom-right border cropped/shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 21, 1),
        interior_8,
        "8px interior shifted"
    );
    assert_eq!(
        read_pixel(&out, 32, 23, 3),
        marker_8,
        "8px center marker shifted"
    );
}

#[test]
fn one_by_one_frame_uv_is_non_degenerate_and_renders() {
    let mut pixels = vec![0u8; 4 * 4 * 4];
    let white = [255, 255, 255, 255];
    write_pixel(&mut pixels, 4, 1, 2, white);

    let mut frames = BTreeMap::new();
    frames.insert("dot".to_owned(), AtlasFrame::new(1, 2, 1, 1));
    let meta = AtlasMeta {
        version: 1,
        image: "dot.rgba".to_owned(),
        width: 4,
        height: 4,
        frames,
        filter: Default::default(),
    };
    let uv = frame_uv(&meta, "dot").unwrap();
    assert!(uv[2] > uv[0] && uv[3] > uv[1]);

    let mut headless = HeadlessRenderer::new(4, 4).unwrap();
    let tex = Texture2D::from_rgba8(
        headless.backend_mut(),
        4,
        4,
        &pixels,
        true,
        "atlas-1x1-test",
    )
    .unwrap();
    let slot = headless.register_texture(tex.id).unwrap();
    let quads = [QuadInstance::sprite(
        [1.5, 1.5],
        [1.0, 1.0],
        0.0,
        uv,
        [1.0; 4],
        slot,
        0.0,
    )];
    headless.render(
        Color::BLACK,
        &quads,
        (4, 4),
        CameraView::centered_on((4, 4)),
        None,
    );
    let out = headless.read_rgba().unwrap();
    assert_eq!(read_pixel(&out, 4, 1, 1), white);
}

#[test]
fn nine_slice_with_extruded_gutter_has_no_edge_seam() {
    // 16x16 atlas: contrasting red outside, 1px extruded gutter around a 6x6 frame at (2, 2).
    let atlas_w = 16u32;
    let atlas_h = 16u32;
    let bleed_neighbor = [255, 0, 0, 255];
    let border_color = [0, 255, 0, 255];
    let center_color = [0, 0, 255, 255];
    let mut pixels = vec![0u8; (atlas_w * atlas_h * 4) as usize];
    for y in 0..atlas_h {
        for x in 0..atlas_w {
            write_pixel(&mut pixels, atlas_w, x, y, bleed_neighbor);
        }
    }
    // 1px extruded border (1..9, 1..9) and 6x6 frame (2..8, 2..8): 2px border, 2px center.
    for y in 1..9 {
        for x in 1..9 {
            let in_center = (4..=5).contains(&x) && (4..=5).contains(&y);
            write_pixel(
                &mut pixels,
                atlas_w,
                x,
                y,
                if in_center {
                    center_color
                } else {
                    border_color
                },
            );
        }
    }

    let mut frames = BTreeMap::new();
    frames.insert("panel".to_owned(), AtlasFrame::new(2, 2, 6, 6));
    let meta = AtlasMeta {
        version: 1,
        image: "panel.rgba".to_owned(),
        width: atlas_w,
        height: atlas_h,
        frames,
        filter: Default::default(),
    };

    let mut headless = HeadlessRenderer::new(20, 20).unwrap();
    let tex = Texture2D::from_rgba8(
        headless.backend_mut(),
        atlas_w,
        atlas_h,
        &pixels,
        true,
        "atlas-uv-test",
    )
    .unwrap();
    let slot = headless.register_texture(tex.id).unwrap();
    let uv = frame_uv(&meta, "panel").unwrap();
    let insets = nine_slice_insets(&meta, "panel", [2.0, 2.0, 2.0, 2.0]).unwrap();
    let quads = [QuadInstance::nine_slice(
        [10.0, 10.0],
        [20.0, 20.0],
        0.0,
        uv,
        insets,
        [2.0, 2.0, 2.0, 2.0],
        [1.0; 4],
        slot,
        0.0,
    )];
    headless.render(
        Color::BLACK,
        &quads,
        (20, 20),
        CameraView::centered_on((20, 20)),
        None,
    );
    let out = headless.read_rgba().unwrap();

    for y in 0..20 {
        for x in 0..20 {
            let px = read_pixel(&out, 20, x, y);
            assert_ne!(px[0], 255, "neighbor red leaked into ({x}, {y}): {px:?}");
        }
    }
    assert_eq!(read_pixel(&out, 20, 0, 0), border_color);
    assert_eq!(read_pixel(&out, 20, 19, 19), border_color);
    assert_eq!(read_pixel(&out, 20, 10, 10), center_color);
}
