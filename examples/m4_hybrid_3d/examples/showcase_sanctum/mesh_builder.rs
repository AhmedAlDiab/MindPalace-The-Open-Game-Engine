//! Reusable procedural 3D mesh builder with CCW outward normals and UVs.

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

    #[allow(clippy::too_many_arguments)]
    pub fn push_tri(
        &mut self,
        p0: [f32; 3],
        p1: [f32; 3],
        p2: [f32; 3],
        uv0: [f32; 2],
        uv1: [f32; 2],
        uv2: [f32; 2],
        color: [u8; 4],
    ) {
        let n = norm3(cross3(sub3(p1, p0), sub3(p2, p0)));
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&[
            Vertex3D::with_color(p0, n, uv0, color),
            Vertex3D::with_color(p1, n, uv1, color),
            Vertex3D::with_color(p2, n, uv2, color),
        ]);
        self.idxs.extend_from_slice(&[base, base + 1, base + 2]);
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

    pub fn push_box_rot_y(
        &mut self,
        center: [f32; 3],
        half: [f32; 3],
        yaw: f32,
        uv_tile: f32,
        color: [u8; 4],
    ) {
        let start = self.verts.len();
        self.push_box([0.0, 0.0, 0.0], half, uv_tile, color);
        let (s, c) = yaw.sin_cos();
        for vert in &mut self.verts[start..] {
            let [x, y, z] = vert.position;
            vert.position = [
                x * c + z * s + center[0],
                y + center[1],
                -x * s + z * c + center[2],
            ];
            let [nx, ny, nz] = vert.normal;
            vert.normal = [nx * c + nz * s, ny, -nx * s + nz * c];
        }
    }
}

pub fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 > 1e-12 {
        let inv = l2.sqrt().recip();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        [0.0, 1.0, 0.0]
    }
}
