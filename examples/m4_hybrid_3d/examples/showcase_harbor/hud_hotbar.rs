//! Bottom-center 6-slot RPG hotbar for Lantern Harbor.

use mp_render_2d::{Font, QuadInstance};
use mp_schema::TextAlign;

use super::atlas_props::UV_ITEMS;
use super::hud::{txt, wood_card};

pub fn build_hotbar(font: &Font, fslot: u32, aslot: u32, out: &mut Vec<QuadInstance>) {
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
