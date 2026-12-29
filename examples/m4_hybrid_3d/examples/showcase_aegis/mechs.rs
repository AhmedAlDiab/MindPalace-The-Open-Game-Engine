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

fn build_vanguard(
    body: &mut MeshBuilder,
    joint: &mut MeshBuilder,
    glow: &mut MeshBuilder,
    pos: [f32; 3],
    yaw: f32,
) {
    let (b0, j0, g0) = (body.verts.len(), joint.verts.len(), glow.verts.len());
    let col = [235, 242, 255, 255];
    let dk = [145, 158, 178, 255];
    // Wide armored feet & reverse-joint legs.
    for &sx in &[-0.44_f32, 0.44] {
        body.push_box([sx, 0.14, 0.08], [0.22, 0.14, 0.36], 0.8, col);
        joint.push_box([sx, 0.58, 0.12], [0.12, 0.38, 0.12], 0.8, dk);
        body.push_box([sx, 0.96, -0.08], [0.16, 0.24, 0.22], 0.8, col);
        joint.push_box([sx, 1.24, -0.02], [0.11, 0.22, 0.14], 0.8, dk);
    }
    // Pelvis & angular armored cockpit torso.
    joint.push_box([0.0, 1.38, 0.0], [0.36, 0.18, 0.30], 0.8, dk);
    body.push_box([0.0, 1.88, 0.06], [0.58, 0.42, 0.48], 0.5, col);
    body.push_box([0.0, 2.34, -0.02], [0.28, 0.14, 0.26], 0.6, col);
    // Left shoulder 6-tube missile pod.
    body.push_box([-0.68, 2.36, 0.0], [0.26, 0.28, 0.32], 0.8, col);
    // Right arm heavy twin-rail cyan rail-cannon.
    joint.push_box([0.74, 1.82, 0.16], [0.16, 0.20, 0.36], 0.8, dk);
    body.push_box([0.74, 1.82, 0.78], [0.14, 0.14, 0.66], 0.6, col);
    glow.push_box([0.74, 1.82, 1.48], [0.09, 0.09, 0.12], 1.0, [255; 4]);
    glow.push_box([0.74, 1.82, 0.90], [0.06, 0.05, 0.48], 1.0, [255; 4]);
    // Cyan cockpit visor & back thruster vents.
    glow.push_box([0.0, 1.96, 0.56], [0.32, 0.08, 0.03], 1.0, [255; 4]);
    glow.push_box([-0.24, 1.92, -0.46], [0.12, 0.18, 0.04], 1.0, [255; 4]);
    glow.push_box([0.24, 1.92, -0.46], [0.12, 0.18, 0.04], 1.0, [255; 4]);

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
    let dk = [132, 138, 152, 255];
    for &sx in &[-0.42_f32, 0.42] {
        body.push_box([sx, 0.13, 0.04], [0.20, 0.13, 0.30], 0.8, obs);
        joint.push_box([sx, 0.62, 0.02], [0.11, 0.42, 0.12], 0.8, dk);
        body.push_box([sx, 1.02, -0.06], [0.15, 0.22, 0.20], 0.8, obs);
    }
    // Predatory angled carapace torso & jagged shoulders.
    let t0 = body.verts.len();
    body.push_box([0.0, 1.72, 0.04], [0.54, 0.40, 0.44], 0.5, obs);
    body.push_box([-0.68, 2.02, 0.02], [0.24, 0.22, 0.28], 0.8, obs);
    body.push_box([0.68, 2.02, 0.02], [0.24, 0.22, 0.28], 0.8, obs);
    body.pitch_range(t0, [0.0, 1.4, 0.0], 0.14);
    // Rotary autocannon arm & plasma lance arm.
    joint.push_box([-0.72, 1.56, 0.48], [0.12, 0.12, 0.52], 0.8, dk);
    joint.push_box([0.72, 1.62, 0.52], [0.10, 0.10, 0.62], 0.8, dk);
    // Glowing crimson optics & weapon tips.
    glow.push_box([-0.18, 1.80, 0.52], [0.11, 0.05, 0.03], 1.0, [255; 4]);
    glow.push_box([0.18, 1.80, 0.52], [0.11, 0.05, 0.03], 1.0, [255; 4]);
    glow.push_box([0.72, 1.62, 1.18], [0.07, 0.07, 0.14], 1.0, [255; 4]);
    glow.push_box([0.0, 1.78, -0.44], [0.22, 0.12, 0.04], 1.0, [255; 4]);

    body.transform_range(b0, pos, yaw);
    joint.transform_range(j0, pos, yaw);
    glow.transform_range(g0, pos, yaw);
}
