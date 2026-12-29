//! Courtyard floor, obsidian dais, pointed Gothic moon arch, and colonnades.

use mp_render_3d::{DrawItem3D, DrawList3D, InstanceData3D, Mesh3D, ObjectUniform};

use super::mesh_builder::MeshBuilder;
use super::mod_types::{IDENTITY, SanctumMaterials, mat_trs};
use super::props::{
    brazier_positions, build_arch, build_brazier_bowl, build_brazier_ember_bed,
    build_brazier_flame, build_brazier_flame_outer, build_energy_rings, build_obelisk,
    build_pillar,
};

pub struct SanctumMeshes {
    floor: Mesh3D,
    dais_stone: Mesh3D,
    dais_bronze: Mesh3D,
    rune_channels: Mesh3D,
    walls_and_rubble: Mesh3D,
    pillar: Mesh3D,
    arch: Mesh3D,
    brazier_bowl: Mesh3D,
    brazier_ember: Mesh3D,
    brazier_flame: Mesh3D,
    brazier_flame_outer: Mesh3D,
    obelisk: Mesh3D,
    energy_rings: Mesh3D,
}

impl SanctumMeshes {
    pub fn build(backend: &mut dyn mp_render::GpuBackend) -> Self {
        Self {
            floor: finish(backend, build_floor()),
            dais_stone: finish(backend, build_dais_stone()),
            dais_bronze: finish(backend, build_dais_bronze()),
            rune_channels: finish(backend, build_rune_channels()),
            walls_and_rubble: finish(backend, build_walls_and_rubble()),
            pillar: finish(backend, build_pillar()),
            arch: finish(backend, build_arch()),
            brazier_bowl: finish(backend, build_brazier_bowl()),
            brazier_ember: finish(backend, build_brazier_ember_bed()),
            brazier_flame: finish(backend, build_brazier_flame()),
            brazier_flame_outer: finish(backend, build_brazier_flame_outer()),
            obelisk: finish(backend, build_obelisk()),
            energy_rings: finish(backend, build_energy_rings()),
        }
    }

    pub fn push_draws(&self, list: &mut DrawList3D, mats: &SanctumMaterials) {
        let single = |list: &mut DrawList3D, m: &Mesh3D, mat, shadow: bool| {
            list.push(DrawItem3D {
                mesh: m.slice(),
                material: mat,
                object: ObjectUniform::new(IDENTITY, [1.0; 4], 24.0, 0.25),
                cast_shadows: shadow,
                depth_override: None,
            });
        };
        single(list, &self.floor, mats.slate, false);
        single(list, &self.dais_stone, mats.obsidian_stone, true);
        single(list, &self.dais_bronze, mats.bronze, true);
        single(list, &self.rune_channels, mats.rune_emissive, false);
        single(list, &self.walls_and_rubble, mats.masonry, true);
        single(list, &self.obelisk, mats.crystal, true);
        single(list, &self.energy_rings, mats.energy_ring, false);

        let mut pillar_inst = Vec::with_capacity(8);
        for &x in &[-5.6_f32, 5.6] {
            for &z in &[-7.4_f32, -3.4, 0.6, 4.6] {
                pillar_inst.push(InstanceData3D::new(
                    mat_trs([x, 0.0, z], [1.0; 3]),
                    [1.0; 4],
                ));
            }
        }
        list.push_instanced(
            self.pillar.slice(),
            mats.masonry,
            &pillar_inst,
            [0.0; 3],
            true,
        );

        let mut arch_inst = Vec::with_capacity(6);
        for &x in &[-5.6_f32, 5.6] {
            for &z in &[-5.4_f32, -1.4, 2.6] {
                arch_inst.push(InstanceData3D::new(
                    mat_trs([x, 4.5, z], [1.0; 3]),
                    [1.0; 4],
                ));
            }
        }
        list.push_instanced(
            self.arch.slice(),
            mats.masonry,
            &arch_inst,
            [0.0, 5.2, 0.0],
            true,
        );

        let mut bowl_inst = Vec::with_capacity(8);
        let mut flame_inst = Vec::with_capacity(8);
        for p in brazier_positions() {
            bowl_inst.push(InstanceData3D::new(mat_trs(p, [1.0; 3]), [1.0; 4]));
            flame_inst.push(InstanceData3D::new(
                mat_trs([p[0], p[1] + 1.07, p[2]], [1.0; 3]),
                [1.0; 4],
            ));
        }
        list.push_instanced(
            self.brazier_bowl.slice(),
            mats.iron,
            &bowl_inst,
            [0.0; 3],
            true,
        );
        list.push_instanced(
            self.brazier_ember.slice(),
            mats.ember_bed,
            &bowl_inst,
            [0.0, 1.08, 0.0],
            false,
        );
        list.push_instanced(
            self.brazier_flame.slice(),
            mats.flame,
            &flame_inst,
            [0.0, 1.5, 0.0],
            false,
        );
        list.push_instanced(
            self.brazier_flame_outer.slice(),
            mats.flame_outer,
            &flame_inst,
            [0.0, 1.5, 0.0],
            false,
        );
    }

    pub fn destroy(self, backend: &mut dyn mp_render::GpuBackend) {
        for m in [
            self.floor,
            self.dais_stone,
            self.dais_bronze,
            self.rune_channels,
            self.walls_and_rubble,
            self.pillar,
            self.arch,
            self.brazier_bowl,
            self.brazier_ember,
            self.brazier_flame,
            self.brazier_flame_outer,
            self.obelisk,
            self.energy_rings,
        ] {
            m.destroy(backend);
        }
    }
}

fn finish(backend: &mut dyn mp_render::GpuBackend, b: MeshBuilder) -> Mesh3D {
    Mesh3D::from_raw(backend, &b.verts, &b.idxs)
}

fn build_floor() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let slate = [215, 224, 244, 255];
    let curb = [180, 190, 212, 255];
    b.push_box([0.0, -0.35, -1.0], [11.5, 0.35, 11.5], 0.38, slate);
    b.push_box([-7.4, 0.25, -1.0], [2.2, 0.25, 10.5], 0.42, curb);
    b.push_box([7.4, 0.25, -1.0], [2.2, 0.25, 10.5], 0.42, curb);
    b.push_box([0.0, 0.25, -10.2], [9.6, 0.25, 1.8], 0.42, curb);
    b
}

fn build_dais_stone() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let cz = -1.6;
    let obs_a = [200, 212, 238, 255];
    let obs_b = [218, 228, 250, 255];
    b.push_frustum([0.0, 0.0, cz], 3.72, 3.56, 0.36, 8, 0.0, obs_a);
    b.push_frustum([0.0, 0.36, cz], 2.76, 2.62, 0.36, 8, 0.0, obs_b);
    b.push_frustum([0.0, 0.72, cz], 1.76, 1.62, 0.42, 8, 0.0, obs_a);
    b.push_box([0.0, 0.18, 2.1], [1.45, 0.18, 0.45], 0.55, obs_b);
    b.push_box([0.0, 0.54, 1.25], [1.25, 0.18, 0.45], 0.55, obs_b);
    b
}

fn build_dais_bronze() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let cz = -1.6;
    let br = [235, 200, 145, 255];
    b.push_frustum([0.0, 0.33, cz], 3.62, 3.62, 0.045, 8, 0.0, br);
    b.push_frustum([0.0, 0.69, cz], 2.66, 2.66, 0.045, 8, 0.0, br);
    b.push_frustum([0.0, 1.11, cz], 1.68, 1.68, 0.055, 8, 0.0, br);
    b.push_torus_tilted(
        [0.0, 1.22, cz],
        1.35,
        0.075,
        24,
        8,
        0.0,
        0.0,
        [225, 188, 128, 255],
    );
    b
}

fn build_rune_channels() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let cz = -1.6;
    let w = [255; 4];
    b.push_box([0.0, 0.02, 5.2], [0.15, 0.02, 3.0], 1.0, w);
    b.push_box([-2.2, 0.02, 2.8], [0.11, 0.02, 2.2], 1.0, w);
    b.push_box([2.2, 0.02, 2.8], [0.11, 0.02, 2.2], 1.0, w);
    b.push_torus_tilted([0.0, 0.03, cz], 4.2, 0.055, 32, 6, 0.0, 0.0, w);
    // Crisp cyan rune inlays on the obsidian dais tiers.
    b.push_torus_tilted([0.0, 0.37, cz], 3.12, 0.042, 24, 6, 0.0, 0.0, w);
    b.push_torus_tilted([0.0, 0.73, cz], 2.16, 0.038, 24, 6, 0.0, 0.0, w);
    b
}

fn build_walls_and_rubble() -> MeshBuilder {
    let mut b = MeshBuilder::new();
    let wall = [196, 206, 228, 255];
    let hi = [212, 220, 240, 255];
    // Flanking rear walls framing the pointed Gothic moon arch.
    b.push_box([-6.2, 3.7, -9.2], [3.2, 3.7, 0.65], 0.35, wall);
    b.push_box([6.2, 3.7, -9.2], [3.2, 3.7, 0.65], 0.35, wall);
    // True pointed Gothic ogival arch voussoirs + spandrel stonework.
    let z = -9.2;
    let steps = 10usize;
    for &side in &[-1.0_f32, 1.0] {
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let x = side * (3.08 * (1.0 - t * 0.92));
            let y = 3.05 + 3.15 * t.powf(0.68);
            let tilt = -side * (0.20 + t * 0.65);
            b.push_box_rot_y([x, y, z], [0.36, 0.32, 0.74], tilt * 0.15, 0.65, hi);
            let top_y = 6.95;
            if top_y > y + 0.45 {
                let sh = (top_y - (y + 0.25)) * 0.5;
                b.push_box([x, y + 0.25 + sh, z], [0.34, sh, 0.62], 0.45, wall);
            }
        }
    }
    // Sculpted Gothic keystone crowning the pointed arch apex.
    b.push_crystal([0.0, 5.95, z], 0.46, 1.05, 4, hi);
    for i in 0..5 {
        let bx = -2.8 + i as f32 * 1.4;
        b.push_box([bx, 7.35, z], [0.42, 0.42, 0.65], 0.4, wall);
    }
    for &sx in &[-8.6_f32, 8.6] {
        b.push_box(
            [sx, 1.45, -1.2],
            [0.55, 1.15, 8.8],
            0.35,
            [188, 198, 220, 255],
        );
        for k in 0..7 {
            let kz = -7.8 + k as f32 * 2.2;
            b.push_box([sx, 2.85, kz], [0.58, 0.35, 0.52], 0.4, hi);
        }
    }
    let rubble: &[([f32; 3], [f32; 3], f32)] = &[
        ([-3.2, 0.16, 5.8], [0.48, 0.16, 0.34], 0.4),
        ([-2.5, 0.12, 6.3], [0.28, 0.12, 0.25], -0.5),
        ([3.4, 0.20, 4.9], [0.52, 0.20, 0.36], -0.3),
        ([2.8, 0.13, 5.5], [0.30, 0.13, 0.22], 0.8),
        ([4.6, 0.22, -4.8], [0.42, 0.22, 0.38], 0.2),
        ([-4.8, 0.18, -5.2], [0.40, 0.18, 0.32], -0.7),
    ];
    for &(c, h, yaw) in rubble {
        b.push_box_rot_y(c, h, yaw, 0.8, [195, 204, 222, 255]);
    }
    b
}
