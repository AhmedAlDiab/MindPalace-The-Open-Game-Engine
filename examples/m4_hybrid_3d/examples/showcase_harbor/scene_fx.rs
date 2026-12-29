//! Catenary lantern ropes, paper lanterns, traveler, spirit, foliage & sparks.

use mp_render_2d::{BlendMode2D, PolygonBatch, QuadInstance, RibbonStyle, push_polyline};

use super::atlas_buildings::UV_TRAVELER;
use super::atlas_props::{UV_LANTERN_CORAL, UV_LANTERN_WARM, UV_SPIRIT};
use super::atlas_tiles::{UV_FOLIAGE, UV_GLOW};

pub fn add_lanterns_characters_and_fx(
    atlas_slot: u32,
    quads: &mut Vec<QuadInstance>,
    glows: &mut Vec<([f32; 2], f32, [f32; 4])>,
    ropes: &mut PolygonBatch,
) {
    let w = [1.0; 4];
    let rope_style = RibbonStyle {
        width: 3.0,
        color: [0.09, 0.06, 0.05, 0.96],
    };
    let spans: &[([f32; 2], [f32; 2], f32, usize)] = &[
        ([124.0, 212.0], [412.0, 216.0], 30.0, 4),
        ([412.0, 216.0], [728.0, 224.0], 34.0, 4),
        ([728.0, 224.0], [984.0, 214.0], 28.0, 3),
    ];
    for &(a, b, sag, count) in spans {
        let mut pts = Vec::with_capacity(17);
        for i in 0..=16 {
            let t = i as f32 / 16.0;
            pts.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t + 4.0 * sag * t * (1.0 - t),
            ]);
        }
        push_polyline(ropes, &pts, rope_style);
        for k in 1..=count {
            let t = k as f32 / (count + 1) as f32;
            let lx = a[0] + (b[0] - a[0]) * t;
            let ly = a[1] + (b[1] - a[1]) * t + 4.0 * sag * t * (1.0 - t) + 15.0;
            let coral = (k + count) % 2 == 1;
            let luv = if coral {
                UV_LANTERN_CORAL
            } else {
                UV_LANTERN_WARM
            };
            let gcol = if coral {
                [1.0, 0.28, 0.14, 0.56]
            } else {
                [1.0, 0.64, 0.16, 0.58]
            };
            quads.push(QuadInstance::sprite(
                [lx, ly],
                [30.0, 34.0],
                0.0,
                luv,
                w,
                atlas_slot,
                5.4,
            ));
            glows.push(([lx, ly], 128.0, gcol));
        }
    }

    // Hero Traveler + floating cyan-gold Lantern Spirit on the foreground pier.
    quads.push(QuadInstance::sdf_with_layer(
        [312.0, 444.0],
        [34.0, 8.0],
        0.0,
        8.0,
        [0.0, 0.0, 0.0, 0.52],
        [0.0; 4],
        0.0,
        5.0,
    ));
    quads.push(QuadInstance::sprite(
        [312.0, 378.0],
        [116.0, 148.0],
        0.0,
        UV_TRAVELER,
        w,
        atlas_slot,
        5.6,
    ));
    glows.push(([360.0, 362.0], 175.0, [1.0, 0.68, 0.20, 0.68]));
    // Warm radial lantern light pool directly on the timber pier planks beneath Lyra.
    glows.push(([362.0, 434.0], 150.0, [1.0, 0.62, 0.18, 0.44]));

    quads.push(QuadInstance::sprite(
        [432.0, 354.0],
        [48.0, 48.0],
        0.0,
        UV_SPIRIT,
        w,
        atlas_slot,
        5.8,
    ));
    glows.push(([432.0, 354.0], 130.0, [0.22, 0.88, 1.0, 0.52]));

    // Crisp silhouetted pine/willow boughs framing outer edges clear of HUD panels.
    quads.push(QuadInstance::sprite(
        [10.0, 148.0],
        [152.0, 128.0],
        0.22,
        UV_FOLIAGE,
        w,
        atlas_slot,
        6.2,
    ));
    quads.push(QuadInstance::sprite(
        [1288.0, 152.0],
        [164.0, 132.0],
        -0.42,
        UV_FOLIAGE,
        [0.85, 0.90, 1.0, 1.0],
        atlas_slot,
        6.2,
    ));

    // Additive golden fireflies & rising warm lantern sparks.
    let sparks: &[(f32, f32, f32, bool)] = &[
        (192.0, 294.0, 16.0, true),
        (264.0, 250.0, 12.0, true),
        (336.0, 304.0, 14.0, true),
        (430.0, 260.0, 18.0, false),
        (482.0, 358.0, 12.0, false),
        (552.0, 298.0, 14.0, true),
        (618.0, 326.0, 12.0, true),
        (704.0, 362.0, 16.0, true),
        (792.0, 286.0, 12.0, true),
        (868.0, 392.0, 14.0, true),
        (936.0, 316.0, 12.0, true),
        (1024.0, 368.0, 14.0, false),
        (146.0, 444.0, 14.0, true),
        (310.0, 422.0, 12.0, true),
        (522.0, 456.0, 14.0, true),
    ];
    for &(sx, sy, sz, warm) in sparks {
        let col = if warm {
            [1.0, 0.78, 0.28, 0.88]
        } else {
            [0.42, 0.94, 1.0, 0.82]
        };
        let mut q = QuadInstance::sprite([sx, sy], [sz, sz], 0.0, UV_GLOW, col, atlas_slot, 6.8);
        q.set_blend_mode(BlendMode2D::Additive);
        quads.push(q);
    }
}
