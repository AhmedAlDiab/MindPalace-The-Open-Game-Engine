//! Shared procedural 3D mesh builder for Aegis Protocol.

use mp_render_3d::Vertex3D;

#[derive(Default)]
pub struct MeshBuilder {
    pub verts: Vec<Vertex3D>,
    pub idxs: Vec<u32>,
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_quad(
        &mut self,
        p0: [f32; 3],
        p1: [f32; 3],
        p2: [f32; 3],
        p3: [f32; 3],
        uv_scale: [f32; 2],
        color: [u8; 4],
    ) {
        let n = norm3(cross3(sub3(p1, p0), sub3(p2, p0)));
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&[
            Vertex3D::with_color(p0, n, [0.0, uv_scale[1]], color),
            Vertex3D::with_color(p1, n, [uv_scale[0], uv_scale[1]], color),
            Vertex3D::with_color(p2, n, [uv_scale[0], 0.0], color),
            Vertex3D::with_color(p3, n, [0.0, 0.0], color),
        ]);
        self.idxs
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn push_box(&mut self, center: [f32; 3], half: [f32; 3], uv_tile: f32, color: [u8; 4]) {
        let (cx, cy, cz) = (center[0], center[1], center[2]);
        let (hx, hy, hz) = (half[0], half[1], half[2]);
        let p = |sx: f32, sy: f32, sz: f32| [cx + sx * hx, cy + sy * hy, cz + sz * hz];
        let u = (hx * 2.0 * uv_tile).max(0.25);
        let v = (hy * 2.0 * uv_tile).max(0.25);
        let w = (hz * 2.0 * uv_tile).max(0.25);
        self.push_quad(
            p(-1.0, -1.0, 1.0),
            p(1.0, -1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
            [u, v],
            color,
        );
        self.push_quad(
            p(1.0, -1.0, -1.0),
            p(-1.0, -1.0, -1.0),
            p(-1.0, 1.0, -1.0),
            p(1.0, 1.0, -1.0),
            [u, v],
            color,
        );
        self.push_quad(
            p(1.0, -1.0, 1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, 1.0, -1.0),
            p(1.0, 1.0, 1.0),
            [w, v],
            color,
        );
        self.push_quad(
            p(-1.0, -1.0, -1.0),
            p(-1.0, -1.0, 1.0),
            p(-1.0, 1.0, 1.0),
            p(-1.0, 1.0, -1.0),
            [w, v],
            color,
        );
        self.push_quad(
            p(-1.0, 1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(1.0, 1.0, -1.0),
            p(-1.0, 1.0, -1.0),
            [u, w],
            color,
        );
        self.push_quad(
            p(-1.0, -1.0, -1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, -1.0, 1.0),
            p(-1.0, -1.0, 1.0),
            [u, w],
            color,
        );
    }

    pub fn push_tile_top(&mut self, center: [f32; 3], half_x: f32, half_z: f32, color: [u8; 4]) {
        let (x, y, z) = (center[0], center[1], center[2]);
        self.push_quad(
            [x - half_x, y, z + half_z],
            [x + half_x, y, z + half_z],
            [x + half_x, y, z - half_z],
            [x - half_x, y, z - half_z],
            [1.0, 1.0],
            color,
        );
    }

    /// Sloped ramp rising along +X from `y0` at `x0` to `y1` at `x1`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_ramp_x(&mut self, x0: f32, x1: f32, z: f32, hz: f32, y0: f32, y1: f32, c: [u8; 4]) {
        let (zn, zp) = (z - hz, z + hz);
        self.push_quad(
            [x0, y0, zp],
            [x1, y1, zp],
            [x1, y1, zn],
            [x0, y0, zn],
            [2.0, 1.0],
            c,
        );
        self.push_quad(
            [x0, y0, zp],
            [x1, y0, zp],
            [x1, y1, zp],
            [x0, y0, zp],
            [1.0, 1.0],
            c,
        );
        self.push_quad(
            [x1, y0, zn],
            [x0, y0, zn],
            [x0, y0, zn],
            [x1, y1, zn],
            [1.0, 1.0],
            c,
        );
        self.push_quad(
            [x1, y0, zp],
            [x1, y0, zn],
            [x1, y1, zn],
            [x1, y1, zp],
            [1.0, 1.0],
            c,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_cylinder(
        &mut self,
        base: [f32; 3],
        r_bot: f32,
        r_top: f32,
        height: f32,
        segs: usize,
        color: [u8; 4],
    ) {
        let (cx, y0, cz) = (base[0], base[1], base[2]);
        let y1 = y0 + height;
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * core::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * core::f32::consts::TAU;
            let p0 = [cx + a0.cos() * r_bot, y0, cz + a0.sin() * r_bot];
            let p1 = [cx + a1.cos() * r_bot, y0, cz + a1.sin() * r_bot];
            let p2 = [cx + a1.cos() * r_top, y1, cz + a1.sin() * r_top];
            let p3 = [cx + a0.cos() * r_top, y1, cz + a0.sin() * r_top];
            self.push_quad(p1, p0, p3, p2, [1.0, 1.0], color);
            if r_top > 0.002 {
                let n = [0.0, 1.0, 0.0];
                let b = self.verts.len() as u32;
                self.verts.extend_from_slice(&[
                    Vertex3D::with_color([cx, y1, cz], n, [0.5, 0.5], color),
                    Vertex3D::with_color(p2, n, [1.0, 0.5], color),
                    Vertex3D::with_color(p3, n, [0.5, 1.0], color),
                ]);
                self.idxs.extend_from_slice(&[b, b + 1, b + 2]);
            }
        }
    }

    pub fn transform_range(&mut self, start: usize, origin: [f32; 3], yaw: f32) {
        let (s, c) = yaw.sin_cos();
        for v in &mut self.verts[start..] {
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

    pub fn pitch_range(&mut self, start: usize, pivot: [f32; 3], pitch: f32) {
        let (s, c) = pitch.sin_cos();
        for v in &mut self.verts[start..] {
            let (x, y, z) = (
                v.position[0] - pivot[0],
                v.position[1] - pivot[1],
                v.position[2] - pivot[2],
            );
            v.position = [
                x + pivot[0],
                y * c - z * s + pivot[1],
                y * s + z * c + pivot[2],
            ];
            let [nx, ny, nz] = v.normal;
            v.normal = [nx, ny * c - nz * s, ny * s + nz * c];
        }
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 > 1e-12 {
        let inv = l2.sqrt().recip();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        [0.0, 1.0, 0.0]
    }
}
