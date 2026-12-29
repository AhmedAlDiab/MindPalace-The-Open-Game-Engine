//! Articulated 3D Hero Knight and two glowing-eyed Sanctum Sentinels.

use mp_render_3d::{DrawItem3D, DrawList3D, Mesh3D, ObjectUniform};

use super::mesh_builder::MeshBuilder;
use super::mod_types::{IDENTITY, SanctumMaterials};

pub struct SanctumCharacters {
    pub knight_armor: Mesh3D,
    pub knight_cloak: Mesh3D,
    pub knight_blade: Mesh3D,
    pub sentinel_armor: Mesh3D,
    pub sentinel_bronze: Mesh3D,
    pub sentinel_glow: Mesh3D,
}

impl SanctumCharacters {
    pub fn build(backend: &mut dyn mp_render::GpuBackend) -> Self {
        let mut knight_armor = MeshBuilder::new();
        let mut knight_cloak = MeshBuilder::new();
        let mut knight_blade = MeshBuilder::new();
        build_hero_knight(&mut knight_armor, &mut knight_cloak, &mut knight_blade);

        let mut sentinel_armor = MeshBuilder::new();
        let mut sentinel_bronze = MeshBuilder::new();
        let mut sentinel_glow = MeshBuilder::new();
        build_sentinel(
            &mut sentinel_armor,
            &mut sentinel_bronze,
            &mut sentinel_glow,
            [2.65, 0.36, 1.05],
            -2.25,
        );
        build_sentinel(
            &mut sentinel_armor,
            &mut sentinel_bronze,
            &mut sentinel_glow,
            [-2.95, 0.36, -0.55],
            2.15,
        );

        Self {
            knight_armor: Mesh3D::from_raw(backend, &knight_armor.verts, &knight_armor.idxs),
            knight_cloak: Mesh3D::from_raw(backend, &knight_cloak.verts, &knight_cloak.idxs),
            knight_blade: Mesh3D::from_raw(backend, &knight_blade.verts, &knight_blade.idxs),
            sentinel_armor: Mesh3D::from_raw(backend, &sentinel_armor.verts, &sentinel_armor.idxs),
            sentinel_bronze: Mesh3D::from_raw(
                backend,
                &sentinel_bronze.verts,
                &sentinel_bronze.idxs,
            ),
            sentinel_glow: Mesh3D::from_raw(backend, &sentinel_glow.verts, &sentinel_glow.idxs),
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
        put(list, &self.knight_cloak, mats.cloak, true);
        put(list, &self.knight_blade, mats.blade_glow, false);
        put(list, &self.sentinel_armor, mats.obsidian_armor, true);
        put(list, &self.sentinel_bronze, mats.bronze, true);
        put(list, &self.sentinel_glow, mats.sentinel_eye, false);
    }

    pub fn destroy(self, backend: &mut dyn mp_render::GpuBackend) {
        for m in [
            self.knight_armor,
            self.knight_cloak,
            self.knight_blade,
            self.sentinel_armor,
            self.sentinel_bronze,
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

fn build_hero_knight(armor: &mut MeshBuilder, cloak: &mut MeshBuilder, blade: &mut MeshBuilder) {
    let pos = [-1.45, 0.0, 3.85];
    let yaw = 0.58; // dramatic 3/4 stance facing toward the obelisk & right sentinel
    let a0 = armor.verts.len();
    let c0 = cloak.verts.len();
    let b0 = blade.verts.len();

    let steel = [215, 224, 240, 255];
    let trim = [180, 198, 225, 255];
    // Boots & greaves
    armor.push_box([-0.22, 0.14, 0.10], [0.11, 0.14, 0.16], 0.5, steel);
    armor.push_box([0.22, 0.14, -0.06], [0.11, 0.14, 0.16], 0.5, steel);
    armor.push_frustum([-0.22, 0.28, 0.08], 0.11, 0.13, 0.56, 8, 0.0, steel);
    armor.push_frustum([0.22, 0.28, -0.04], 0.11, 0.13, 0.56, 8, 0.0, steel);
    // Waist / tassets
    armor.push_box([0.0, 0.96, 0.0], [0.28, 0.16, 0.20], 0.5, trim);
    // Torso breastplate
    armor.push_frustum([0.0, 1.12, 0.0], 0.26, 0.36, 0.62, 8, 0.0, steel);
    // Layered pauldrons
    armor.push_box_rot_y([-0.44, 1.62, 0.0], [0.20, 0.16, 0.20], 0.25, 0.5, steel);
    armor.push_box_rot_y([0.44, 1.62, 0.0], [0.20, 0.16, 0.20], -0.25, 0.5, steel);
    // Left arm & heater shield
    armor.push_box([-0.48, 1.24, -0.10], [0.10, 0.28, 0.10], 0.5, steel);
    armor.push_box(
        [-0.62, 1.18, -0.28],
        [0.06, 0.44, 0.28],
        0.4,
        [195, 210, 238, 255],
    );
    // Right arm holding blade out to the right so it clears the obelisk silhouette.
    armor.push_box([0.52, 1.38, -0.16], [0.11, 0.24, 0.11], 0.5, steel);
    // Crested helmet
    armor.push_frustum([0.0, 1.76, 0.0], 0.18, 0.16, 0.36, 8, 0.0, steel);
    armor.push_box(
        [0.0, 2.16, 0.02],
        [0.04, 0.10, 0.20],
        0.5,
        [220, 230, 245, 255],
    );

    // Continuous flowing crimson-velvet cloak draped smoothly back from the shoulders.
    let c_data = [
        (
            [0.0, 1.56, 0.24],
            [0.32, 0.22, 0.035],
            -0.22,
            [235, 68, 76, 255],
        ),
        (
            [0.02, 1.24, 0.34],
            [0.37, 0.24, 0.035],
            -0.28,
            [218, 52, 62, 255],
        ),
        (
            [0.05, 0.90, 0.46],
            [0.43, 0.25, 0.035],
            -0.32,
            [198, 40, 50, 255],
        ),
        (
            [0.08, 0.56, 0.59],
            [0.49, 0.24, 0.03],
            -0.36,
            [170, 32, 42, 255],
        ),
    ];
    for (p, h, pitch, col) in c_data {
        let s0 = cloak.verts.len();
        cloak.push_box([0.0, 0.0, 0.0], h, 0.9, col);
        let (sp, cp) = f32::sin_cos(pitch);
        for v in &mut cloak.verts[s0..] {
            let [x, y, z] = v.position;
            v.position = [x + p[0], y * cp - z * sp + p[1], y * sp + z * cp + p[2]];
            let [nx, ny, nz] = v.normal;
            v.normal = [nx, ny * cp - nz * sp, ny * sp + nz * cp];
        }
    }

    // Glowing cyan visor slit + outward-angled runeblade against the dark stone.
    blade.push_box(
        [0.0, 1.94, -0.16],
        [0.11, 0.03, 0.02],
        1.0,
        [230, 255, 255, 255],
    );
    blade.push_box(
        [0.74, 1.44, -0.22],
        [0.22, 0.045, 0.045],
        1.0,
        [200, 225, 255, 255],
    );
    let tip0 = blade.verts.len();
    blade.push_crystal([0.0, 0.0, 0.0], 0.068, 1.65, 4, [210, 252, 255, 255]);
    let tilt = -0.96_f32;
    let (st, ct) = tilt.sin_cos();
    for v in &mut blade.verts[tip0..] {
        let [x, y, z] = v.position;
        v.position = [x * ct - y * st + 0.76, x * st + y * ct + 1.46, z - 0.22];
    }

    transform_range(armor, a0, pos, yaw);
    transform_range(cloak, c0, pos, yaw);
    transform_range(blade, b0, pos, yaw);
}

fn build_sentinel(
    armor: &mut MeshBuilder,
    bronze: &mut MeshBuilder,
    glow: &mut MeshBuilder,
    pos: [f32; 3],
    yaw: f32,
) {
    let a0 = armor.verts.len();
    let z0 = bronze.verts.len();
    let g0 = glow.verts.len();

    let dark = [145, 152, 175, 255];
    let trim = [240, 200, 140, 255];
    // Heavy legs
    armor.push_frustum([-0.28, 0.0, 0.0], 0.16, 0.20, 0.96, 6, 0.0, dark);
    armor.push_frustum([0.28, 0.0, 0.0], 0.16, 0.20, 0.96, 6, 0.0, dark);
    // Broad armored torso
    armor.push_frustum([0.0, 0.94, 0.0], 0.34, 0.48, 0.96, 6, 0.0, dark);
    // Jagged broad pauldrons
    armor.push_box([-0.58, 1.82, 0.0], [0.24, 0.22, 0.26], 1.2, dark);
    armor.push_box([0.58, 1.82, 0.0], [0.24, 0.22, 0.26], 1.2, dark);
    // Helmet & gauntlets
    armor.push_frustum([0.0, 1.92, 0.0], 0.22, 0.18, 0.46, 6, 0.0, dark);
    armor.push_box([-0.56, 1.32, 0.04], [0.12, 0.36, 0.13], 1.2, dark);
    armor.push_box([0.56, 1.36, -0.14], [0.12, 0.36, 0.13], 1.2, dark);

    // Bronze trim: horns, chest crest, halberd shaft.
    bronze.push_crystal([-0.18, 2.30, 0.0], 0.06, 0.46, 5, trim);
    bronze.push_crystal([0.18, 2.30, 0.0], 0.06, 0.46, 5, trim);
    bronze.push_box([0.0, 1.48, -0.34], [0.22, 0.26, 0.07], 1.2, trim);
    bronze.push_frustum([0.62, 0.0, -0.26], 0.045, 0.045, 2.65, 6, 0.0, trim);

    // Glowing amber-crimson eyes, slim chest core, and halberd tip.
    glow.push_box(
        [-0.08, 2.16, -0.20],
        [0.052, 0.022, 0.022],
        1.0,
        [255, 190, 120, 255],
    );
    glow.push_box(
        [0.08, 2.16, -0.20],
        [0.052, 0.022, 0.022],
        1.0,
        [255, 190, 120, 255],
    );
    glow.push_box(
        [0.0, 1.48, -0.40],
        [0.045, 0.08, 0.02],
        1.0,
        [255, 140, 75, 255],
    );
    glow.push_crystal([0.62, 2.58, -0.26], 0.10, 0.58, 4, [255, 170, 95, 255]);

    transform_range(armor, a0, pos, yaw);
    transform_range(bronze, z0, pos, yaw);
    transform_range(glow, g0, pos, yaw);
}
