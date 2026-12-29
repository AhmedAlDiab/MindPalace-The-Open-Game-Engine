//! Articulated cobalt-and-white Vanguard mech & obsidian-and-crimson Raiders.

use mp_render_3d::{DrawItem3D, DrawList3D, Mesh3D, ObjectUniform};

use super::materials::{AegisMaterials, IDENTITY};
use super::mesh_builder::MeshBuilder;

pub const VANGUARD_HEAD: [f32; 3] = [-2.6, 2.95, 1.6];
pub const VANGUARD_MUZZLE: [f32; 3] = [-1.15, 1.78, 0.45];
pub const RAIDER1_HEAD: [f32; 3] = [0.2, 2.95, -3.4];
pub const RAIDER1_CHEST: [f32; 3] = [0.2, 1.65, -3.4];
pub const RAIDER2_HEAD: [f32; 3] = [4.6, 4.05, -1.6];

pub struct AegisMechs {
    vanguard_body: Mesh3D,
    vanguard_joints: Mesh3D,
    vanguard_glow: Mesh3D,
    raider_body: Mesh3D,
    raider_joints: Mesh3D,
    raider_glow: Mesh3D,
}

impl AegisMechs {
    pub fn build(b: &mut dyn mp_render::GpuBackend) -> Self {
        let (mut vb, mut vj, mut vg) = (MeshBuilder::new(), MeshBuilder::new(), MeshBuilder::new());
        build_vanguard(&mut vb, &mut vj, &mut vg, [-2.6, 0.0, 1.6], 2.34);

        let (mut rb, mut rj, mut rg) = (MeshBuilder::new(), MeshBuilder::new(), MeshBuilder::new());
        build_raider(&mut rb, &mut rj, &mut rg, [0.2, 0.0, -3.4], -0.62);
        build_raider(&mut rb, &mut rj, &mut rg, [4.6, 1.1, -1.6], -1.42);

        let m = |b: &mut dyn mp_render::GpuBackend, mb: MeshBuilder| {
            Mesh3D::from_raw(b, &mb.verts, &mb.idxs)
        };
        Self {
            vanguard_body: m(b, vb),
            vanguard_joints: m(b, vj),
            vanguard_glow: m(b, vg),
            raider_body: m(b, rb),
            raider_joints: m(b, rj),
            raider_glow: m(b, rg),
        }
    }

    pub fn push_draws(&self, list: &mut DrawList3D, mats: &AegisMaterials) {
        let put = |list: &mut DrawList3D, m: &Mesh3D, mat, shadow: bool| {
            list.push(DrawItem3D {
                mesh: m.slice(),
                material: mat,
                object: ObjectUniform::new(IDENTITY, [1.0; 4], 48.0, 0.55),
                cast_shadows: shadow,
                depth_override: None,
            });
        };
        put(list, &self.vanguard_body, mats.cobalt, true);
        put(list, &self.vanguard_joints, mats.steel, true);
        put(list, &self.vanguard_glow, mats.glow_cyan, false);
        put(list, &self.raider_body, mats.obsidian, true);
        put(list, &self.raider_joints, mats.steel, true);
        put(list, &self.raider_glow, mats.glow_crimson, false);
    }

    pub fn destroy(self, b: &mut dyn mp_render::GpuBackend) {
        for m in [
            self.vanguard_body,
            self.vanguard_joints,
            self.vanguard_glow,
            self.raider_body,
            self.raider_joints,
            self.raider_glow,
        ] {
            m.destroy(b);
        }
    }
}

fn push_contact_ring(joint: &mut MeshBuilder, radius: f32) {
    let dark = [38, 44, 58, 255];
    joint.push_cylinder([0.0, 0.042, 0.0], radius, radius * 0.94, 0.04, 14, dark);
}

fn build_vanguard(
    body: &mut MeshBuilder,
    joint: &mut MeshBuilder,
    glow: &mut MeshBuilder,
    pos: [f32; 3],
    yaw: f32,
) {
    let (b0, j0, g0) = (body.verts.len(), joint.verts.len(), glow.verts.len());
    let col = [235, 242, 255, 255];
    let dk = [132, 145, 168, 255];
    // Dark ground-contact pad so cobalt legs pop cleanly off cyan holo grid.
    push_contact_ring(joint, 0.86);
    // Bent reverse-joint legs with splayed armored feet & knee actuators.
    for &sx in &[-0.44_f32, 0.44] {
        body.push_tapered_box([sx, 0.14, 0.14], [0.24, 0.36], [0.16, 0.24], 0.12, col);
        let s1 = joint.verts.len();
        joint.push_cylinder([0.0, 0.0, 0.0], 0.11, 0.09, 0.62, 8, dk);
        joint.pitch_range(s1, [0.0; 3], -0.22);
        joint.transform_range(s1, [sx, 0.20, 0.04], 0.0);
        joint.push_cylinder_z([sx - 0.11, 0.78, -0.06], 0.13, 0.13, 0.22, 8, dk);
        let s2 = body.verts.len();
        body.push_tapered_box([0.0, 0.28, 0.0], [0.15, 0.18], [0.18, 0.22], 0.28, col);
        body.pitch_range(s2, [0.0; 3], 0.24);
        body.transform_range(s2, [sx, 0.76, -0.08], 0.0);
    }
    // Pelvis & tapered armored cockpit carapace.
    joint.push_tapered_box([0.0, 1.36, 0.0], [0.30, 0.26], [0.40, 0.32], 0.18, dk);
    body.push_tapered_box([0.0, 1.90, 0.06], [0.48, 0.42], [0.62, 0.50], 0.44, col);
    body.push_tapered_box([0.0, 2.38, -0.04], [0.32, 0.28], [0.20, 0.20], 0.14, col);
    // Angled left shoulder missile pod + right armored pauldron.
    let lp0 = body.verts.len();
    body.push_tapered_box([-0.74, 2.28, 0.0], [0.24, 0.30], [0.20, 0.26], 0.26, col);
    body.pitch_range(lp0, [-0.74, 2.28, 0.0], -0.10);
    body.push_tapered_box([0.68, 2.18, 0.06], [0.22, 0.28], [0.16, 0.22], 0.18, col);
    // Right arm heavy cylindrical twin-rail cyan rail-cannon.
    joint.push_cylinder_z([0.74, 1.82, -0.06], 0.15, 0.14, 0.44, 10, dk);
    body.push_cylinder_z([0.74, 1.82, 0.26], 0.11, 0.085, 1.18, 10, col);
    joint.push_cylinder_z([0.74, 1.82, 0.96], 0.125, 0.125, 0.14, 10, dk);
    glow.push_cylinder_z([0.74, 1.82, 1.42], 0.065, 0.045, 0.12, 8, [255; 4]);
    glow.push_box([0.74, 1.82, 0.86], [0.05, 0.04, 0.44], 1.0, [255; 4]);
    // Recessed cyan cockpit visor & back thruster vents.
    glow.push_box([0.0, 1.98, 0.56], [0.30, 0.065, 0.025], 1.0, [255; 4]);
    glow.push_box([-0.24, 1.92, -0.46], [0.11, 0.16, 0.03], 1.0, [255; 4]);
    glow.push_box([0.24, 1.92, -0.46], [0.11, 0.16, 0.03], 1.0, [255; 4]);

    body.transform_range(b0, pos, yaw);
    joint.transform_range(j0, pos, yaw);
    glow.transform_range(g0, pos, yaw);
}

fn build_raider(
    body: &mut MeshBuilder,
    joint: &mut MeshBuilder,
    glow: &mut MeshBuilder,
    pos: [f32; 3],
    yaw: f32,
) {
    let (b0, j0, g0) = (body.verts.len(), joint.verts.len(), glow.verts.len());
    let obs = [215, 215, 228, 255];
    let dk = [126, 134, 150, 255];
    push_contact_ring(joint, 0.80);
    for &sx in &[-0.42_f32, 0.42] {
        body.push_tapered_box([sx, 0.12, 0.08], [0.22, 0.30], [0.14, 0.20], 0.11, obs);
        let s1 = joint.verts.len();
        joint.push_cylinder([0.0, 0.0, 0.0], 0.10, 0.085, 0.64, 8, dk);
        joint.pitch_range(s1, [0.0; 3], -0.18);
        joint.transform_range(s1, [sx, 0.18, 0.02], 0.0);
        body.push_tapered_box([sx, 1.04, -0.06], [0.14, 0.18], [0.17, 0.22], 0.24, obs);
    }
    // Predatory sloped carapace torso & beveled angular shoulders.
    let t0 = body.verts.len();
    body.push_tapered_box([0.0, 1.72, 0.04], [0.46, 0.38], [0.58, 0.48], 0.42, obs);
    body.push_tapered_box([-0.68, 2.02, 0.02], [0.24, 0.26], [0.16, 0.20], 0.24, obs);
    body.push_tapered_box([0.68, 2.02, 0.02], [0.24, 0.26], [0.16, 0.20], 0.24, obs);
    body.pitch_range(t0, [0.0, 1.4, 0.0], 0.16);
    // Cylindrical rotary autocannon & plasma lance barrels.
    joint.push_cylinder_z([-0.72, 1.56, 0.02], 0.11, 0.09, 0.92, 8, dk);
    joint.push_cylinder_z([0.72, 1.62, 0.02], 0.095, 0.075, 1.08, 8, dk);
    // Glowing crimson optics & weapon tips.
    glow.push_box([-0.18, 1.82, 0.50], [0.10, 0.045, 0.025], 1.0, [255; 4]);
    glow.push_box([0.18, 1.82, 0.50], [0.10, 0.045, 0.025], 1.0, [255; 4]);
    glow.push_cylinder_z([0.72, 1.62, 1.08], 0.055, 0.04, 0.14, 8, [255; 4]);
    glow.push_box([0.0, 1.78, -0.44], [0.20, 0.10, 0.03], 1.0, [255; 4]);

    body.transform_range(b0, pos, yaw);
    joint.transform_range(j0, pos, yaw);
    glow.transform_range(g0, pos, yaw);
}
