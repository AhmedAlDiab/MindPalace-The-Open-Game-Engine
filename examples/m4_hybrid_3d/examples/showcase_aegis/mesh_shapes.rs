//! Tapered armor and horizontal barrel helpers for Aegis Protocol MeshBuilder.

use super::mesh_builder::MeshBuilder;

impl MeshBuilder {
    /// Tapered beveled box for angled mech torso, cockpit, and pauldron plates.
    #[allow(clippy::too_many_arguments)]
    pub fn push_tapered_box(
        &mut self,
        center: [f32; 3],
        bot: [f32; 2],
        top: [f32; 2],
        hy: f32,
        color: [u8; 4],
    ) {
        let (cx, cy, cz) = (center[0], center[1], center[2]);
        let (bx, bz) = (bot[0], bot[1]);
        let (tx, tz) = (top[0], top[1]);
        let b = |sx: f32, sz: f32| [cx + sx * bx, cy - hy, cz + sz * bz];
        let t = |sx: f32, sz: f32| [cx + sx * tx, cy + hy, cz + sz * tz];
        self.push_quad(
            b(-1.0, 1.0),
            b(1.0, 1.0),
            t(1.0, 1.0),
            t(-1.0, 1.0),
            [1.0, 1.0],
            color,
        );
        self.push_quad(
            b(1.0, -1.0),
            b(-1.0, -1.0),
            t(-1.0, -1.0),
            t(1.0, -1.0),
            [1.0, 1.0],
            color,
        );
        self.push_quad(
            b(1.0, 1.0),
            b(1.0, -1.0),
            t(1.0, -1.0),
            t(1.0, 1.0),
            [1.0, 1.0],
            color,
        );
        self.push_quad(
            b(-1.0, -1.0),
            b(-1.0, 1.0),
            t(-1.0, 1.0),
            t(-1.0, -1.0),
            [1.0, 1.0],
            color,
        );
        self.push_quad(
            t(-1.0, 1.0),
            t(1.0, 1.0),
            t(1.0, -1.0),
            t(-1.0, -1.0),
            [1.0, 1.0],
            color,
        );
        self.push_quad(
            b(-1.0, -1.0),
            b(1.0, -1.0),
            b(1.0, 1.0),
            b(-1.0, 1.0),
            [1.0, 1.0],
            color,
        );
    }

    /// Horizontal cylindrical weapon barrel extending along +Z from `base`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_cylinder_z(
        &mut self,
        base: [f32; 3],
        r_back: f32,
        r_front: f32,
        len: f32,
        segs: usize,
        color: [u8; 4],
    ) {
        let s0 = self.verts.len();
        self.push_cylinder([0.0, 0.0, 0.0], r_back, r_front, len, segs, color);
        for v in &mut self.verts[s0..] {
            let [x, y, z] = v.position;
            v.position = [x + base[0], z + base[1], y + base[2]];
            let [nx, ny, nz] = v.normal;
            v.normal = [nx, nz, ny];
        }
    }
}
