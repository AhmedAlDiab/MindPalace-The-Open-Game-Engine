//! World scene assembly: quay, piers, buildings, and moored wooden skiffs.

use mp_render_2d::{PolygonBatch, QuadInstance};

use super::atlas_buildings::{UV_BOATHOUSE, UV_LIGHTHOUSE, UV_SHOP, UV_TAVERN};
use super::atlas_props::{UV_BOLLARD, UV_CRATE};
use super::atlas_tiles::{UV_COBBLE, UV_SKIFF, UV_TIMBER, UV_WALL};
use super::scene_fx::add_lanterns_characters_and_fx;

pub struct HarborScene {
    pub quads: Vec<QuadInstance>,
    pub glows: Vec<([f32; 2], f32, [f32; 4])>,
    pub ropes: PolygonBatch,
}

pub fn build_scene(atlas_slot: u32) -> HarborScene {
    let mut quads = Vec::new();
    let mut glows = Vec::new();
    let mut ropes = PolygonBatch::new();
    let w = [1.0; 4];

    // Distant headland lighthouse.
    quads.push(QuadInstance::sprite(
        [1136.0, 322.0],
        [88.0, 132.0],
        0.0,
        UV_LIGHTHOUSE,
        w,
        atlas_slot,
        1.0,
    ));
    glows.push(([1136.0, 276.0], 240.0, [1.0, 0.78, 0.34, 0.50]));

    // Harbor stone quay wall & wet cobblestone terrace band (y = 330..404).
    for i in 0..10 {
        let x = 64.0 + i as f32 * 128.0;
        quads.push(QuadInstance::sprite(
            [x, 384.0],
            [128.0, 48.0],
            0.0,
            UV_WALL,
            w,
            atlas_slot,
            2.0,
        ));
        quads.push(QuadInstance::sprite(
            [x, 344.0],
            [128.0, 44.0],
            0.0,
            UV_COBBLE,
            [0.92, 0.94, 1.0, 1.0],
            atlas_slot,
            2.2,
        ));
    }

    // Staggered multi-story harbor village skyline with varied heights & setbacks.
    quads.push(QuadInstance::sprite(
        [152.0, 198.0],
        [270.0, 326.0],
        0.0,
        UV_TAVERN,
        w,
        atlas_slot,
        3.0,
    ));
    quads.push(QuadInstance::sprite(
        [418.0, 260.0],
        [232.0, 224.0],
        0.0,
        UV_SHOP,
        [0.95, 0.94, 0.98, 1.0],
        atlas_slot,
        2.9,
    ));
    quads.push(QuadInstance::sprite(
        [684.0, 266.0],
        [238.0, 226.0],
        0.0,
        UV_BOATHOUSE,
        w,
        atlas_slot,
        2.8,
    ));
    quads.push(QuadInstance::sprite(
        [956.0, 210.0],
        [222.0, 314.0],
        0.0,
        UV_TAVERN,
        [0.80, 0.84, 0.96, 1.0],
        atlas_slot,
        2.95,
    ));

    // Warm window glow pools spilling onto the facades & quay.
    for &(gx, gy, sz, col) in &[
        (164.0, 266.0, 215.0, [1.0, 0.56, 0.14, 0.34]),
        (422.0, 288.0, 180.0, [1.0, 0.48, 0.16, 0.30]),
        (688.0, 286.0, 165.0, [1.0, 0.58, 0.18, 0.28]),
        (948.0, 272.0, 165.0, [1.0, 0.50, 0.16, 0.28]),
    ] {
        glows.push(([gx, gy], sz, col));
    }

    // Timber piers and support pilings dipping into the water.
    for i in 0..5 {
        let px = 64.0 + i as f32 * 116.0;
        quads.push(QuadInstance::sprite(
            [px, 444.0],
            [116.0, 56.0],
            0.0,
            UV_TIMBER,
            w,
            atlas_slot,
            4.0,
        ));
        quads.push(QuadInstance::sdf_with_layer(
            [px - 44.0, 494.0],
            [9.0, 28.0],
            0.0,
            2.0,
            [0.06, 0.04, 0.03, 1.0],
            [0.0; 4],
            0.0,
            3.8,
        ));
        if i < 4 {
            let next_x = 64.0 + (i + 1) as f32 * 116.0 - 44.0;
            quads.push(QuadInstance::line(
                [px - 44.0, 470.0],
                [next_x, 512.0],
                4.5,
                [0.09, 0.06, 0.04, 0.95],
                3.7,
            ));
            quads.push(QuadInstance::line(
                [px - 44.0, 512.0],
                [next_x, 470.0],
                4.0,
                [0.07, 0.05, 0.03, 0.88],
                3.6,
            ));
        }
    }
    for i in 0..2 {
        let px = 980.0 + i as f32 * 116.0;
        quads.push(QuadInstance::sprite(
            [px, 424.0],
            [116.0, 44.0],
            0.0,
            UV_TIMBER,
            [0.92, 0.90, 0.96, 1.0],
            atlas_slot,
            4.0,
        ));
        quads.push(QuadInstance::sdf_with_layer(
            [px + 38.0, 466.0],
            [8.0, 24.0],
            0.0,
            2.0,
            [0.06, 0.04, 0.03, 1.0],
            [0.0; 4],
            0.0,
            3.8,
        ));
    }

    // Bollards, crates, and moored wooden skiffs with contact shadows.
    for &(bx, by) in &[(130.0, 412.0), (506.0, 412.0), (924.0, 404.0)] {
        quads.push(QuadInstance::sprite(
            [bx, by],
            [38.0, 42.0],
            0.0,
            UV_BOLLARD,
            w,
            atlas_slot,
            4.5,
        ));
    }
    // Stacked crates & wooden barrels along the stone seawall.
    quads.push(QuadInstance::sprite(
        [196.0, 410.0],
        [42.0, 42.0],
        0.0,
        UV_CRATE,
        w,
        atlas_slot,
        4.6,
    ));
    quads.push(QuadInstance::sprite(
        [234.0, 414.0],
        [34.0, 34.0],
        0.0,
        UV_CRATE,
        [0.85, 0.82, 0.86, 1.0],
        atlas_slot,
        4.6,
    ));
    for &(bx, by) in &[(562.0, 356.0), (584.0, 356.0), (573.0, 336.0)] {
        quads.push(QuadInstance::sdf_with_layer(
            [bx, by],
            [11.0, 13.5],
            0.0,
            5.0,
            [0.08, 0.038, 0.018, 1.0],
            [0.025, 0.018, 0.016, 1.0],
            1.6,
            3.6,
        ));
        for hy in [-6.0_f32, 6.0] {
            quads.push(QuadInstance::sdf_with_layer(
                [bx, by + hy],
                [10.5, 1.4],
                0.0,
                0.5,
                [0.022, 0.024, 0.032, 1.0],
                [0.0; 4],
                0.0,
                3.7,
            ));
        }
    }
    quads.push(QuadInstance::sdf_with_layer(
        [738.0, 540.0],
        [98.0, 16.0],
        0.0,
        16.0,
        [0.0, 0.0, 0.0, 0.55],
        [0.0; 4],
        0.0,
        4.6,
    ));
    quads.push(QuadInstance::sprite(
        [738.0, 504.0],
        [224.0, 108.0],
        0.03,
        UV_SKIFF,
        w,
        atlas_slot,
        4.8,
    ));
    quads.push(QuadInstance::sdf_with_layer(
        [1066.0, 514.0],
        [72.0, 12.0],
        0.0,
        12.0,
        [0.0, 0.0, 0.0, 0.52],
        [0.0; 4],
        0.0,
        4.4,
    ));
    quads.push(QuadInstance::sprite(
        [1066.0, 486.0],
        [164.0, 80.0],
        -0.04,
        UV_SKIFF,
        [0.84, 0.88, 0.98, 1.0],
        atlas_slot,
        4.6,
    ));
    glows.push(([834.0, 478.0], 110.0, [1.0, 0.62, 0.16, 0.56]));

    add_lanterns_characters_and_fx(atlas_slot, &mut quads, &mut glows, &mut ropes);
    HarborScene {
        quads,
        glows,
        ropes,
    }
}
