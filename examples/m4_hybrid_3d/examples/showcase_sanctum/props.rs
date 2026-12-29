//! Braziers, flames, arcane obelisk, and translucent energy rings.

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

pub fn build_brazier_bowl() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_box(
        [0.0, 0.12, 0.0],
        [0.44, 0.12, 0.44],
        1.0,
        [220, 195, 160, 255],
    );
    b.push_frustum(
        [0.0, 0.24, 0.0],
        0.28,
        0.16,
        0.58,
        8,
        0.0,
        [240, 215, 175, 255],
    );
    b.push_frustum(
        [0.0, 0.78, 0.0],
        0.22,
        0.52,
        0.34,
        10,
        0.0,
        [255, 230, 185, 255],
    );
    b.push_torus_tilted(
        [0.0, 1.12, 0.0],
        0.50,
        0.055,
        16,
        6,
        0.0,
        0.0,
        [255, 225, 170, 255],
    );
    b
}

pub fn build_brazier_flame() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_frustum(
        [0.0, 0.02, 0.0],
        0.28,
        0.02,
        0.78,
        6,
        0.0,
        [255, 210, 120, 255],
    );
    b.push_frustum(
        [0.10, 0.04, 0.08],
        0.15,
        0.01,
        0.56,
        5,
        0.0,
        [255, 130, 40, 255],
    );
    b.push_frustum(
        [-0.10, 0.04, -0.07],
        0.14,
        0.01,
        0.50,
        5,
        0.0,
        [255, 115, 30, 255],
    );
    b.push_frustum(
        [-0.04, 0.06, 0.12],
        0.11,
        0.01,
        0.42,
        5,
        0.0,
        [255, 160, 55, 255],
    );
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
        [220, 226, 240, 255],
        [235, 240, 252, 255],
        [225, 232, 246, 255],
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
        b.push_box([0.0, y, z], [0.46, 0.34, 0.22], 0.7, [215, 224, 240, 255]);
    }
    b.push_box(
        [0.0, 2.26, 0.0],
        [0.56, 0.26, 2.08],
        0.45,
        [195, 204, 224, 255],
    );
    b
}
