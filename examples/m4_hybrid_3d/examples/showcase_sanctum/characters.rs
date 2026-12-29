//! Sculpted 3D Hero Knight (Sir Aldric) and horned Sanctum Sentinels.

use mp_render_3d::{DrawItem3D, DrawList3D, Mesh3D, ObjectUniform};

use super::mesh_builder::MeshBuilder;
use super::mod_types::{IDENTITY, SanctumMaterials};

pub struct SanctumCharacters {
    pub knight_armor: Mesh3D,
    pub knight_trim: Mesh3D,
    pub knight_cloak: Mesh3D,
    pub knight_blade: Mesh3D,
    pub sentinel_armor: Mesh3D,
    pub sentinel_bronze: Mesh3D,
    pub sentinel_steel: Mesh3D,
    pub sentinel_glow: Mesh3D,
}

impl SanctumCharacters {
    pub fn build(backend: &mut dyn mp_render::GpuBackend) -> Self {
        let mut knight_armor = MeshBuilder::new();
        let mut knight_trim = MeshBuilder::new();
        let mut knight_cloak = MeshBuilder::new();
        let mut knight_blade = MeshBuilder::new();
        build_hero_knight(
            &mut knight_armor,
            &mut knight_trim,
            &mut knight_cloak,
            &mut knight_blade,
        );

        let mut sentinel_armor = MeshBuilder::new();
        let mut sentinel_bronze = MeshBuilder::new();
        let mut sentinel_steel = MeshBuilder::new();
        let mut sentinel_glow = MeshBuilder::new();
        build_sentinel(
            &mut sentinel_armor,
            &mut sentinel_bronze,
            &mut sentinel_steel,
            &mut sentinel_glow,
            [2.65, 0.36, 1.05],
            -2.25,
        );
        build_sentinel(
            &mut sentinel_armor,
            &mut sentinel_bronze,
            &mut sentinel_steel,
            &mut sentinel_glow,
            [-2.95, 0.36, -0.55],
            2.15,
        );

        let mk = |b: &mut dyn mp_render::GpuBackend, mb: &MeshBuilder| {
            Mesh3D::from_raw(b, &mb.verts, &mb.idxs)
        };
        Self {
            knight_armor: mk(backend, &knight_armor),
            knight_trim: mk(backend, &knight_trim),
            knight_cloak: mk(backend, &knight_cloak),
            knight_blade: mk(backend, &knight_blade),
            sentinel_armor: mk(backend, &sentinel_armor),
            sentinel_bronze: mk(backend, &sentinel_bronze),
            sentinel_steel: mk(backend, &sentinel_steel),
            sentinel_glow: mk(backend, &sentinel_glow),
        }
    }

    pub fn push_draws(&self, list: &mut DrawList3D, mats: &SanctumMaterials) {
        let put = |list: &mut DrawList3D, m: &Mesh3D, mat, shadow: bool| {
            list.push(DrawItem3D {
                mesh: m.slice(),
                material: mat,
                object: ObjectUniform::new(IDENTITY, [1.0; 4], 42.0, 0.55),
                cast_shadows: shadow,
                depth_override: None,
            });
        };
        put(list, &self.knight_armor, mats.steel, true);
        put(list, &self.knight_trim, mats.gold_trim, true);
        put(list, &self.knight_cloak, mats.cloak, true);
        put(list, &self.knight_blade, mats.blade_glow, false);
        put(list, &self.sentinel_armor, mats.obsidian_armor, true);
        put(list, &self.sentinel_bronze, mats.bronze, true);
        put(list, &self.sentinel_steel, mats.steel, true);
        put(list, &self.sentinel_glow, mats.sentinel_eye, false);
    }

    pub fn destroy(self, backend: &mut dyn mp_render::GpuBackend) {
        for m in [
            self.knight_armor,
            self.knight_trim,
            self.knight_cloak,
            self.knight_blade,
            self.sentinel_armor,
            self.sentinel_bronze,
            self.sentinel_steel,
            self.sentinel_glow,
        ] {
            m.destroy(backend);
        }
    }
}

fn transform_range(b: &mut MeshBuilder, start: usize, origin: [f32; 3], yaw: f32) {
    let (s, c) = yaw.sin_cos();
    for v in &mut b.verts[start..] {
        let [x, y, z] = v.position;
        v.position = [
            x * c + z * s + origin[0],
            y + origin[1],
            -x * s + z * c + origin[2],
        ];
        let [nx, ny, nz] = v.normal;
        v.normal = [nx * c + nz * s, ny, -nx * s + nz * c];
    }
}

fn build_hero_knight(
    armor: &mut MeshBuilder,
    trim: &mut MeshBuilder,
    cloak: &mut MeshBuilder,
    blade: &mut MeshBuilder,
) {
    let pos = [-1.45, 0.0, 3.85];
    let yaw = 0.56;
    let (a0, t0, c0, b0) = (
        armor.verts.len(),
        trim.verts.len(),
        cloak.verts.len(),
        blade.verts.len(),
    );

    let steel = [208, 218, 236, 255];
    let steel_dark = [168, 178, 200, 255];
    let gold = [245, 204, 128, 255];

    // Sabatons & tapered greaves
    armor.push_frustum([-0.22, 0.0, 0.08], 0.12, 0.10, 0.18, 8, 0.0, steel_dark);
    armor.push_frustum([0.22, 0.0, -0.04], 0.12, 0.10, 0.18, 8, 0.0, steel_dark);
    armor.push_frustum([-0.22, 0.18, 0.06], 0.11, 0.14, 0.68, 10, 0.0, steel);
    armor.push_frustum([0.22, 0.18, -0.04], 0.11, 0.14, 0.68, 10, 0.0, steel);
    // Waist belt, tassets & tapered cuirass
    trim.push_frustum([0.0, 0.86, 0.0], 0.30, 0.28, 0.12, 10, 0.0, gold);
    armor.push_frustum([0.0, 0.98, 0.0], 0.25, 0.38, 0.72, 10, 0.0, steel);
    trim.push_frustum([0.0, 1.56, 0.0], 0.38, 0.36, 0.07, 10, 0.0, gold);
    // Rounded dome pauldrons with gold rim bands
    armor.push_dome([-0.42, 1.58, 0.0], 0.24, 0.22, 0.24, 4, 10, steel);
    armor.push_dome([0.42, 1.58, 0.0], 0.24, 0.22, 0.24, 4, 10, steel);
    trim.push_torus_tilted([-0.42, 1.56, 0.0], 0.22, 0.03, 12, 6, 0.0, 0.25, gold);
    trim.push_torus_tilted([0.42, 1.56, 0.0], 0.22, 0.03, 12, 6, 0.0, -0.25, gold);
    // Left arm extended diagonally left holding the glowing runeblade against dark stone
    armor.push_frustum([-0.50, 1.24, -0.10], 0.09, 0.12, 0.34, 8, 0.0, steel);
    // Right arm holding beveled heater shield on right flank
    armor.push_frustum([0.50, 1.22, -0.06], 0.09, 0.12, 0.34, 8, 0.0, steel);
    armor.push_box_rot_y([0.62, 1.22, -0.22], [0.05, 0.42, 0.26], -0.22, 0.4, steel);
    trim.push_box_rot_y([0.65, 1.22, -0.24], [0.03, 0.32, 0.04], -0.22, 0.5, gold);
    trim.push_box_rot_y([0.65, 1.32, -0.24], [0.03, 0.04, 0.18], -0.22, 0.5, gold);
    // Sculpted visor helm with rounded crown & subtle gold crest
    armor.push_frustum([0.0, 1.72, 0.0], 0.19, 0.17, 0.30, 10, 0.0, steel);
    armor.push_dome([0.0, 2.00, 0.0], 0.175, 0.18, 0.185, 4, 10, steel);
    trim.push_box([0.0, 2.15, 0.01], [0.026, 0.048, 0.13], 0.5, gold);

    // Continuous draped crimson cloak with sinusoidal fabric folds
    cloak.push_cloak_mesh();

    // Glowing cyan visor slit + runeblade angled diagonally LEFT against dark stone
    blade.push_box(
        [0.0, 1.92, -0.17],
        [0.10, 0.025, 0.02],
        1.0,
        [230, 255, 255, 255],
    );
    trim.push_box([-0.68, 1.34, -0.14], [0.22, 0.04, 0.045], 1.0, gold);
    let tip0 = blade.verts.len();
    blade.push_crystal([0.0, 0.0, 0.0], 0.062, 1.72, 4, [215, 252, 255, 255]);
    let tilt = 0.88_f32;
    let (st, ct) = tilt.sin_cos();
    for v in &mut blade.verts[tip0..] {
        let [x, y, z] = v.position;
        v.position = [x * ct - y * st - 0.72, x * st + y * ct + 1.36, z - 0.14];
    }

    transform_range(armor, a0, pos, yaw);
    transform_range(trim, t0, pos, yaw);
    transform_range(cloak, c0, pos, yaw);
    transform_range(blade, b0, pos, yaw);
}

fn build_sentinel(
    armor: &mut MeshBuilder,
    bronze: &mut MeshBuilder,
    steel: &mut MeshBuilder,
    glow: &mut MeshBuilder,
    pos: [f32; 3],
    yaw: f32,
) {
    let (a0, z0, s0, g0) = (
        armor.verts.len(),
        bronze.verts.len(),
        steel.verts.len(),
        glow.verts.len(),
    );

    let dark = [140, 150, 174, 255];
    let trim = [235, 196, 132, 255];
    let blade_col = [210, 222, 240, 255];

    // Heavy tapered legs & greaves
    armor.push_frustum([-0.28, 0.0, 0.0], 0.17, 0.21, 0.96, 8, 0.0, dark);
    armor.push_frustum([0.28, 0.0, 0.0], 0.17, 0.21, 0.96, 8, 0.0, dark);
    // Broad sculpted cuirass & domed pauldrons
    armor.push_frustum([0.0, 0.94, 0.0], 0.34, 0.50, 0.98, 8, 0.0, dark);
    armor.push_dome([-0.56, 1.82, 0.0], 0.26, 0.22, 0.28, 4, 10, dark);
    armor.push_dome([0.56, 1.82, 0.0], 0.26, 0.22, 0.28, 4, 10, dark);
    bronze.push_torus_tilted([-0.56, 1.78, 0.0], 0.25, 0.032, 12, 6, 0.0, 0.2, trim);
    bronze.push_torus_tilted([0.56, 1.78, 0.0], 0.25, 0.032, 12, 6, 0.0, -0.2, trim);
    // Sculpted domed helm & gauntlets
    armor.push_frustum([0.0, 1.94, 0.0], 0.22, 0.19, 0.36, 8, 0.0, dark);
    armor.push_dome([0.0, 2.28, 0.0], 0.19, 0.18, 0.20, 4, 8, dark);
    armor.push_frustum([-0.56, 1.18, 0.04], 0.10, 0.13, 0.52, 8, 0.0, dark);
    armor.push_frustum([0.56, 1.22, -0.14], 0.10, 0.13, 0.52, 8, 0.0, dark);

    // Swept bronze horns, chest crest, and halberd shaft
    for &sx in &[-1.0_f32, 1.0] {
        let h0 = bronze.verts.len();
        bronze.push_crystal([0.0, 0.0, 0.0], 0.055, 0.52, 5, trim);
        let tilt = sx * 0.42;
        let (st, ct) = tilt.sin_cos();
        for v in &mut bronze.verts[h0..] {
            let [x, y, z] = v.position;
            v.position = [
                x * ct - y * st + sx * 0.18,
                x * st + y * ct + 2.26,
                z - 0.02,
            ];
        }
    }
    bronze.push_box([0.0, 1.48, -0.35], [0.22, 0.24, 0.06], 1.2, trim);
    bronze.push_frustum([0.62, 0.0, -0.26], 0.042, 0.042, 2.68, 8, 0.0, trim);

    // Tapered metallic steel halberd head (axe crescent + spear tip, no yellow cone)
    steel.push_crystal([0.62, 2.60, -0.26], 0.075, 0.62, 4, blade_col);
    steel.push_box_rot_y(
        [0.78, 2.48, -0.26],
        [0.16, 0.22, 0.025],
        0.12,
        0.6,
        blade_col,
    );

    // Crisp recessed glowing amber-crimson eye slits + slim chest rune
    glow.push_box(
        [-0.08, 2.16, -0.20],
        [0.055, 0.02, 0.02],
        1.0,
        [255, 190, 120, 255],
    );
    glow.push_box(
        [0.08, 2.16, -0.20],
        [0.055, 0.02, 0.02],
        1.0,
        [255, 190, 120, 255],
    );
    glow.push_box(
        [0.0, 1.48, -0.41],
        [0.042, 0.08, 0.02],
        1.0,
        [255, 140, 75, 255],
    );

    transform_range(armor, a0, pos, yaw);
    transform_range(bronze, z0, pos, yaw);
    transform_range(steel, s0, pos, yaw);
    transform_range(glow, g0, pos, yaw);
}
