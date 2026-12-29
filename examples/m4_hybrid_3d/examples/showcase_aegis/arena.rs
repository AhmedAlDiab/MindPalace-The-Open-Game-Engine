//! Multi-tiered elevated sci-fi fortress arena, cover, radar tower & holo grid.

use mp_render_3d::{DrawItem3D, DrawList3D, InstanceData3D, Mesh3D, ObjectUniform};

use super::materials::{AegisMaterials, IDENTITY, mat_trs};
use super::mesh_builder::MeshBuilder;

pub struct AegisArena {
    deck: Mesh3D,
    under_steel: Mesh3D,
    hazard_trim: Mesh3D,
    conduits: Mesh3D,
    cover_unit: Mesh3D,
    crate_unit: Mesh3D,
    radar: Mesh3D,
    radar_beacon: Mesh3D,
    holo_move: Mesh3D,
    holo_threat: Mesh3D,
}

impl AegisArena {
    pub fn build(b: &mut dyn mp_render::GpuBackend) -> Self {
        let m = |b: &mut dyn mp_render::GpuBackend, mb: MeshBuilder| {
            Mesh3D::from_raw(b, &mb.verts, &mb.idxs)
        };
        Self {
            deck: m(b, build_deck()),
            under_steel: m(b, build_under_steel()),
            hazard_trim: m(b, build_hazard_trim()),
            conduits: m(b, build_conduits()),
            cover_unit: m(b, build_cover_unit()),
            crate_unit: m(b, build_crate_unit()),
            radar: m(b, build_radar()),
            radar_beacon: m(b, build_radar_beacon()),
            holo_move: m(b, build_holo_move()),
            holo_threat: m(b, build_holo_threat()),
        }
    }

    pub fn push_draws(&self, list: &mut DrawList3D, mats: &AegisMaterials) {
        let put = |list: &mut DrawList3D, m: &Mesh3D, mat, shadow: bool| {
            list.push(DrawItem3D {
                mesh: m.slice(),
                material: mat,
                object: ObjectUniform::new(IDENTITY, [1.0; 4], 24.0, 0.25),
                cast_shadows: shadow,
                depth_override: None,
            });
        };
        put(list, &self.deck, mats.concrete, true);
        put(list, &self.under_steel, mats.deck_dark, false);
        put(list, &self.hazard_trim, mats.hazard, true);
        put(list, &self.conduits, mats.conduit_cyan, false);
        put(list, &self.radar, mats.steel, true);
        put(list, &self.radar_beacon, mats.glow_crimson, false);
        put(list, &self.holo_move, mats.holo_move, false);
        put(list, &self.holo_threat, mats.holo_threat, false);

        let barriers = [
            mat_trs([0.8, 0.0, 0.4], [1.0; 3]),
            mat_trs([-0.6, 0.0, 3.0], [1.0; 3]),
            mat_trs([2.4, 1.1, 1.8], [0.9, 1.0, 0.9]),
            mat_trs([-2.8, 0.0, -2.0], [1.0; 3]),
        ]
        .map(|x| InstanceData3D::new(x, [1.0; 4]));
        list.push_instanced(
            self.cover_unit.slice(),
            mats.steel,
            &barriers,
            [0.0; 3],
            true,
        );

        let crates = [
            mat_trs([-4.6, 0.0, 1.6], [1.0; 3]),
            mat_trs([-4.6, 0.8, 1.6], [0.85; 3]),
            mat_trs([-3.4, 0.0, 2.6], [1.0; 3]),
            mat_trs([4.6, 1.1, -0.4], [0.95; 3]),
            mat_trs([4.6, 1.1, 0.7], [0.85; 3]),
        ]
        .map(|x| InstanceData3D::new(x, [1.0; 4]));
        list.push_instanced(
            self.crate_unit.slice(),
            mats.crate_mat,
            &crates,
            [0.0; 3],
            true,
        );
    }

    pub fn destroy(self, b: &mut dyn mp_render::GpuBackend) {
        for m in [
            self.deck,
            self.under_steel,
            self.hazard_trim,
            self.conduits,
            self.cover_unit,
            self.crate_unit,
            self.radar,
            self.radar_beacon,
            self.holo_move,
            self.holo_threat,
        ] {
            m.destroy(b);
        }
    }
}

fn build_deck() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    // Main fortress tactical platform (12x10).
    b.push_box(
        [0.0, -0.35, 0.0],
        [6.0, 0.35, 5.0],
        0.5,
        [215, 224, 240, 255],
    );
    // Elevated upper command tier on the +X side (Raider-02 high ground).
    b.push_box(
        [3.8, 0.55, 1.2],
        [2.2, 0.55, 3.8],
        0.5,
        [230, 238, 252, 255],
    );
    // Elevated northwest radar pad.
    b.push_box(
        [-4.2, 0.45, -3.4],
        [1.8, 0.45, 1.6],
        0.5,
        [222, 230, 245, 255],
    );
    // Sloped access ramp connecting main deck to elevated command tier.
    b.push_ramp_x(-0.2, 1.6, 2.2, 1.0, 0.0, 1.1, [220, 228, 242, 255]);
    b
}

fn build_under_steel() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let dark = [148, 158, 178, 255];
    let leg_col = [128, 138, 158, 255];
    // Under-deck mechanical housing & cooling-vent superstructure.
    b.push_box([0.0, -1.05, 0.0], [5.4, 0.40, 4.4], 0.4, dark);
    b.push_box([0.0, -1.72, 0.0], [3.6, 0.34, 2.8], 0.5, leg_col);
    for &vx in &[-2.4_f32, -0.8, 0.8, 2.4] {
        b.push_box([vx, -1.76, 2.84], [0.42, 0.20, 0.08], 0.8, dark);
        b.push_box([vx, -1.76, -2.84], [0.42, 0.20, 0.08], 0.8, dark);
    }
    // Support columns braced with angled diagonal steel trusses.
    for &(x, z) in &[(-4.4, -3.6), (4.4, -3.6), (-4.4, 3.6), (4.4, 3.6)] {
        b.push_box([x, -3.2, z], [0.52, 2.1, 0.52], 0.6, leg_col);
        let sx = if x < 0.0 { 1.0 } else { -1.0 };
        let sz = if z < 0.0 { 1.0 } else { -1.0 };
        for i in 0..4 {
            let t = i as f32 / 3.0;
            let bx = x + sx * (0.55 + t * 1.35);
            let by = -2.35 + t * 1.15;
            b.push_box([bx, by, z], [0.28, 0.14, 0.16], 0.8, dark);
            let bz = z + sz * (0.55 + t * 1.15);
            b.push_box([x, by, bz], [0.16, 0.14, 0.28], 0.8, dark);
        }
    }
    b
}

fn build_hazard_trim() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let w = [255; 4];
    b.push_box([0.0, -0.05, 5.04], [6.02, 0.14, 0.10], 0.75, w);
    b.push_box([6.04, -0.05, 0.0], [0.10, 0.14, 5.02], 0.75, w);
    b.push_box([1.62, 1.02, 1.2], [0.10, 0.16, 3.82], 0.75, w);
    b.push_box([3.8, 1.02, 5.04], [2.22, 0.16, 0.10], 0.75, w);
    b.push_box([-2.42, 0.82, -3.4], [0.10, 0.14, 1.62], 0.75, w);
    b
}

fn build_conduits() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let w = [255; 4];
    b.push_box([0.0, 0.02, 0.2], [4.2, 0.03, 0.12], 1.0, w);
    b.push_box([-2.2, 0.02, -1.6], [0.12, 0.03, 2.4], 1.0, w);
    b.push_box([3.8, 1.12, -1.2], [1.6, 0.03, 0.10], 1.0, w);
    // Subtle cyan emissive strips along the under-deck mechanical housing.
    b.push_box([0.0, -1.48, 2.86], [3.2, 0.05, 0.05], 1.0, w);
    b.push_box([3.66, -1.48, 0.0], [0.05, 0.05, 2.5], 1.0, w);
    b
}

fn build_cover_unit() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_box(
        [0.0, 0.42, 0.0],
        [0.92, 0.42, 0.24],
        0.8,
        [185, 198, 218, 255],
    );
    b.push_box(
        [0.0, 0.88, 0.0],
        [0.76, 0.08, 0.28],
        0.8,
        [225, 232, 245, 255],
    );
    b
}

fn build_crate_unit() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_box(
        [0.0, 0.40, 0.0],
        [0.42, 0.40, 0.42],
        1.0,
        [225, 232, 220, 255],
    );
    b
}

fn build_radar() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let (rx, rz) = (-4.4, -3.2);
    b.push_box(
        [rx, 1.25, rz],
        [0.65, 0.35, 0.65],
        0.8,
        [180, 190, 210, 255],
    );
    b.push_cylinder([rx, 1.6, rz], 0.24, 0.14, 1.45, 8, [205, 215, 232, 255]);
    b.push_box_rot_y(
        [rx, 3.15, rz],
        [0.85, 0.50, 0.12],
        0.72,
        0.8,
        [235, 240, 250, 255],
    );
    b.push_cylinder([rx, 3.55, rz], 0.05, 0.03, 0.55, 6, [215, 224, 240, 255]);
    b
}

fn build_radar_beacon() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_box([-4.4, 4.18, -3.2], [0.11, 0.11, 0.11], 1.0, [255; 4]);
    b
}

fn build_holo_move() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let tiles: &[(f32, f32)] = &[
        (-3.4, 0.6),
        (-2.2, 0.6),
        (-1.0, 0.6),
        (-3.4, 1.8),
        (-2.2, 1.8),
        (-1.0, 1.8),
        (-2.2, 3.0),
        (-1.0, 3.0),
        (0.2, 1.8),
    ];
    for &(tx, tz) in tiles {
        b.push_tile_top([tx, 0.04, tz], 0.56, 0.56, [255; 4]);
    }
    b
}

fn build_holo_threat() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    b.push_tile_top([0.2, 0.04, -3.4], 0.62, 0.62, [255; 4]);
    b.push_tile_top([4.6, 1.14, -1.6], 0.62, 0.62, [255; 4]);
    b
}

impl MeshBuilder {
    pub fn push_box_rot_y(&mut self, c: [f32; 3], h: [f32; 3], yaw: f32, uv: f32, col: [u8; 4]) {
        let s0 = self.verts.len();
        self.push_box([0.0, 0.0, 0.0], h, uv, col);
        self.transform_range(s0, c, yaw);
    }
}
