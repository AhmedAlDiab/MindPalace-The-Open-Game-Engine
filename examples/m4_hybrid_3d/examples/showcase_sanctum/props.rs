//! Braziers, layered flames, arcane obelisk, and translucent energy rings.

use super::mesh_builder::MeshBuilder;

pub fn brazier_positions() -> [[f32; 3]; 8] {
    [
        [-4.1, 0.0, -7.2],
        [4.1, 0.0, -7.2],
        [-4.1, 0.0, -3.2],
        [4.1, 0.0, -3.2],
        [-4.1, 0.0, 0.8],
        [4.1, 0.0, 0.8],
        [-4.1, 0.0, 4.4],
        [4.1, 0.0, 4.4],
    ]
}

/// Sculpted dark cast-iron basin with stepped pedestal, ribs, and flared rim.
pub fn build_brazier_bowl() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let iron = [165, 172, 188, 255];
    let iron_dark = [122, 128, 144, 255];
    b.push_box([0.0, 0.09, 0.0], [0.46, 0.09, 0.46], 1.0, iron_dark);
    b.push_frustum([0.0, 0.18, 0.0], 0.34, 0.22, 0.16, 8, 0.0, iron);
    b.push_frustum([0.0, 0.34, 0.0], 0.19, 0.16, 0.44, 8, 0.10, iron_dark);
    b.push_torus_tilted([0.0, 0.78, 0.0], 0.20, 0.04, 14, 6, 0.0, 0.0, iron);
    b.push_frustum([0.0, 0.78, 0.0], 0.22, 0.50, 0.32, 12, 0.0, iron_dark);
    b.push_torus_tilted([0.0, 1.10, 0.0], 0.51, 0.06, 18, 7, 0.0, 0.0, iron);
    for i in 0..4 {
        let a = (i as f32) * core::f32::consts::FRAC_PI_2 + 0.35;
        let rx = a.cos() * 0.42;
        let rz = a.sin() * 0.42;
        b.push_box_rot_y([rx, 0.96, rz], [0.045, 0.16, 0.045], a, 1.0, iron);
    }
    b
}

/// Glowing ember bed disk nestled inside the iron brazier basin.
pub fn build_brazier_ember_bed() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_frustum(
        [0.0, 1.04, 0.0],
        0.38,
        0.30,
        0.07,
        12,
        0.0,
        [255, 110, 32, 255],
    );
    b.push_dome(
        [0.0, 1.08, 0.0],
        0.26,
        0.08,
        0.26,
        3,
        10,
        [255, 155, 52, 255],
    );
    b
}

/// Inner white-gold curved flame core tongues.
pub fn build_brazier_flame() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_flame_tongue(
        [0.0, 0.02, 0.0],
        0.18,
        0.74,
        [0.06, -0.04],
        0.2,
        [255, 240, 185, 255],
        [255, 195, 78, 255],
    );
    b.push_flame_tongue(
        [-0.08, 0.03, 0.05],
        0.11,
        0.52,
        [-0.09, 0.05],
        1.4,
        [255, 232, 160, 255],
        [255, 170, 58, 255],
    );
    b
}

/// Outer translucent amber/orange flame tongues + rising ember sparks.
pub fn build_brazier_flame_outer() -> MeshBuilder {
    type TongueSpec = ([f32; 3], f32, f32, [f32; 2], f32);
    let mut b = MeshBuilder::new();
    let tongues: [TongueSpec; 4] = [
        ([0.02, 0.0, -0.02], 0.30, 0.96, [-0.08, 0.05], 0.8),
        ([0.14, 0.02, 0.09], 0.19, 0.72, [0.16, 0.08], 2.1),
        ([-0.15, 0.02, -0.08], 0.18, 0.66, [-0.14, -0.10], 3.4),
        ([-0.03, 0.03, 0.15], 0.15, 0.58, [0.05, 0.14], 4.6),
    ];
    for (p, r, h, bend, ph) in tongues {
        b.push_flame_tongue(p, r, h, bend, ph, [255, 145, 38, 255], [255, 72, 18, 255]);
    }
    let sparks: [[f32; 3]; 5] = [
        [0.14, 0.92, -0.06],
        [-0.16, 1.04, 0.10],
        [0.05, 1.18, 0.14],
        [-0.08, 1.28, -0.12],
        [0.18, 1.35, 0.04],
    ];
    for sp in sparks {
        b.push_crystal(sp, 0.022, 0.055, 4, [255, 220, 120, 255]);
    }
    b
}

pub fn build_obelisk() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let cz = -1.6;
    b.push_crystal([0.0, 1.38, cz], 0.92, 4.9, 6, [225, 250, 255, 255]);
    b.push_crystal(
        [-1.45, 2.35, cz + 0.55],
        0.26,
        1.15,
        5,
        [200, 245, 255, 255],
    );
    b.push_crystal([1.50, 2.85, cz - 0.35], 0.24, 1.05, 5, [200, 245, 255, 255]);
    b.push_crystal([0.75, 4.25, cz + 1.05], 0.19, 0.85, 5, [220, 250, 255, 255]);
    b.push_crystal(
        [-0.90, 4.05, cz - 0.95],
        0.18,
        0.78,
        5,
        [220, 250, 255, 255],
    );
    b
}

pub fn build_energy_rings() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let cz = -1.6;
    b.push_torus_tilted(
        [0.0, 3.2, cz],
        1.95,
        0.10,
        36,
        8,
        0.26,
        0.18,
        [180, 245, 255, 255],
    );
    b.push_torus_tilted(
        [0.0, 3.5, cz],
        2.55,
        0.06,
        40,
        8,
        -0.32,
        0.28,
        [140, 235, 255, 255],
    );
    b.push_torus_tilted(
        [0.0, 1.85, cz],
        1.55,
        0.08,
        32,
        8,
        0.08,
        -0.14,
        [180, 245, 255, 255],
    );
    b
}

pub fn build_pillar() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let (p1, p2, p3) = (
        [210, 218, 236, 255],
        [226, 232, 248, 255],
        [215, 224, 242, 255],
    );
    b.push_box([0.0, 0.28, 0.0], [0.74, 0.28, 0.74], 0.6, p1);
    b.push_box([0.0, 0.66, 0.0], [0.60, 0.12, 0.60], 0.7, p2);
    b.push_frustum([0.0, 0.78, 0.0], 0.50, 0.44, 3.65, 16, 0.12, p3);
    b.push_box([0.0, 4.55, 0.0], [0.68, 0.18, 0.68], 0.7, p2);
    b.push_box([0.0, 4.82, 0.0], [0.80, 0.12, 0.80], 0.6, p1);
    b
}

pub fn build_arch() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    for i in 0..16 {
        let t = i as f32 / 15.0;
        let z = -1.85 + t * 3.7;
        let d = (t - 0.5).abs() * 2.0;
        let y = 1.68 * (1.0 - d.powf(1.55)) + 0.30;
        b.push_box([0.0, y, z], [0.46, 0.34, 0.22], 0.7, [205, 216, 236, 255]);
    }
    b.push_box(
        [0.0, 2.26, 0.0],
        [0.56, 0.26, 2.08],
        0.45,
        [188, 198, 220, 255],
    );
    b
}
