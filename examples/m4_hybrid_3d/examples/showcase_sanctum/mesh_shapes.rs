//! Curved and faceted procedural primitives for MeshBuilder.

use mp_render_3d::Vertex3D;

use super::mesh_builder::{MeshBuilder, norm3};

impl MeshBuilder {
    #[allow(clippy::too_many_arguments)]
    pub fn push_frustum(
        &mut self,
        center_y: [f32; 3],
        r_bot: f32,
        r_top: f32,
        height: f32,
        segs: usize,
        flute: f32,
        color: [u8; 4],
    ) {
        let (cx, y0, cz) = (center_y[0], center_y[1], center_y[2]);
        let y1 = y0 + height;
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * core::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * core::f32::consts::TAU;
            let f0 = if flute > 0.0 && i % 2 == 1 {
                1.0 - flute
            } else {
                1.0
            };
            let f1 = if flute > 0.0 && (i + 1) % 2 == 1 {
                1.0 - flute
            } else {
                1.0
            };
            let p0 = [cx + a0.cos() * r_bot * f0, y0, cz + a0.sin() * r_bot * f0];
            let p1 = [cx + a1.cos() * r_bot * f1, y0, cz + a1.sin() * r_bot * f1];
            let p2 = [cx + a1.cos() * r_top * f1, y1, cz + a1.sin() * r_top * f1];
            let p3 = [cx + a0.cos() * r_top * f0, y1, cz + a0.sin() * r_top * f0];
            self.push_quad(p1, p0, p3, p2, [1.0, (height * 0.5).max(0.5)], color);
            if r_top > 0.001 {
                let u1 = [0.5 + a1.cos() * 0.5, 0.5 + a1.sin() * 0.5];
                let u0 = [0.5 + a0.cos() * 0.5, 0.5 + a0.sin() * 0.5];
                self.push_tri([cx, y1, cz], p2, p3, [0.5, 0.5], u1, u0, color);
            }
            if r_bot > 0.001 {
                let u0 = [0.5 + a0.cos() * 0.5, 0.5 + a0.sin() * 0.5];
                let u1 = [0.5 + a1.cos() * 0.5, 0.5 + a1.sin() * 0.5];
                self.push_tri([cx, y0, cz], p0, p1, [0.5, 0.5], u0, u1, color);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_torus_tilted(
        &mut self,
        center: [f32; 3],
        major: f32,
        minor: f32,
        major_segs: usize,
        minor_segs: usize,
        tilt_x: f32,
        tilt_z: f32,
        color: [u8; 4],
    ) {
        let (sx, cx) = tilt_x.sin_cos();
        let (sz, cz) = tilt_z.sin_cos();
        let xf = |p: [f32; 3]| -> [f32; 3] {
            let y1 = p[1] * cx - p[2] * sx;
            let z1 = p[1] * sx + p[2] * cx;
            [
                center[0] + p[0] * cz - y1 * sz,
                center[1] + p[0] * sz + y1 * cz,
                center[2] + z1,
            ]
        };
        let xfn = |n: [f32; 3]| -> [f32; 3] {
            let y1 = n[1] * cx - n[2] * sx;
            let z1 = n[1] * sx + n[2] * cx;
            norm3([n[0] * cz - y1 * sz, n[0] * sz + y1 * cz, z1])
        };
        for i in 0..major_segs {
            let u0 = (i as f32 / major_segs as f32) * core::f32::consts::TAU;
            let u1 = ((i + 1) as f32 / major_segs as f32) * core::f32::consts::TAU;
            for j in 0..minor_segs {
                let v0 = (j as f32 / minor_segs as f32) * core::f32::consts::TAU;
                let v1 = ((j + 1) as f32 / minor_segs as f32) * core::f32::consts::TAU;
                let pt = |u: f32, v: f32| {
                    let r = major + minor * v.cos();
                    let p = [r * u.cos(), minor * v.sin(), r * u.sin()];
                    let n = [v.cos() * u.cos(), v.sin(), v.cos() * u.sin()];
                    (xf(p), xfn(n))
                };
                let (p0, n0) = pt(u0, v0);
                let (p1, n1) = pt(u1, v0);
                let (p2, n2) = pt(u1, v1);
                let (p3, n3) = pt(u0, v1);
                let base = self.verts.len() as u32;
                self.verts.extend_from_slice(&[
                    Vertex3D::with_color(p0, n0, [0.0, 0.0], color),
                    Vertex3D::with_color(p1, n1, [1.0, 0.0], color),
                    Vertex3D::with_color(p2, n2, [1.0, 1.0], color),
                    Vertex3D::with_color(p3, n3, [0.0, 1.0], color),
                ]);
                self.idxs
                    .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
            }
        }
    }

    pub fn push_crystal(&mut self, c: [f32; 3], r: f32, h: f32, sides: usize, col: [u8; 4]) {
        let mid_y = c[1] + h * 0.72;
        let tip_y = c[1] + h;
        let bot_y = c[1] - h * 0.08;
        for i in 0..sides {
            let a0 = (i as f32 / sides as f32) * core::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / sides as f32) * core::f32::consts::TAU;
            let r0 = r * if i % 2 == 0 { 1.0 } else { 0.88 };
            let r1 = r * if (i + 1) % 2 == 0 { 1.0 } else { 0.88 };
            let b0 = [c[0] + a0.cos() * r0, c[1], c[2] + a0.sin() * r0];
            let b1 = [c[0] + a1.cos() * r1, c[1], c[2] + a1.sin() * r1];
            let m0 = [
                c[0] + a0.cos() * r0 * 0.82,
                mid_y,
                c[2] + a0.sin() * r0 * 0.82,
            ];
            let m1 = [
                c[0] + a1.cos() * r1 * 0.82,
                mid_y,
                c[2] + a1.sin() * r1 * 0.82,
            ];
            self.push_quad(b1, b0, m0, m1, [1.0, 2.0], col);
            self.push_tri(
                m1,
                m0,
                [c[0], tip_y, c[2]],
                [1.0, 1.0],
                [0.0, 1.0],
                [0.5, 0.0],
                col,
            );
            self.push_tri(
                b0,
                b1,
                [c[0], bot_y, c[2]],
                [0.0, 0.0],
                [1.0, 0.0],
                [0.5, 1.0],
                col,
            );
        }
    }

    /// Curved tapered organic flame tongue rising from `base` with sinusoidal sway.
    #[allow(clippy::too_many_arguments)]
    pub fn push_flame_tongue(
        &mut self,
        base: [f32; 3],
        radius: f32,
        height: f32,
        bend: [f32; 2],
        phase: f32,
        col_bot: [u8; 4],
        col_top: [u8; 4],
    ) {
        let rings = 6usize;
        let sides = 7usize;
        let lerp_c = |a: [u8; 4], b: [u8; 4], t: f32| -> [u8; 4] {
            [
                (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
                (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
                (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
                255,
            ]
        };
        let ring_pt = |t: f32, ang: f32| -> [f32; 3] {
            let sway = (t * core::f32::consts::PI * 1.45 + phase).sin() * t * 0.085;
            let cx = base[0] + bend[0] * t * t + sway;
            let cz = base[2] + bend[1] * t * t + sway * 0.55;
            let cy = base[1] + height * t;
            let bulge = (1.0 - t * 0.92).powf(0.75) * (0.85 + 0.35 * (t * 2.4).sin().max(0.0));
            let r = radius * bulge;
            [cx + ang.cos() * r, cy, cz + ang.sin() * r]
        };
        for r_idx in 0..rings {
            let t0 = r_idx as f32 / rings as f32;
            let t1 = (r_idx + 1) as f32 / rings as f32;
            let col = lerp_c(col_bot, col_top, (t0 + t1) * 0.5);
            for s in 0..sides {
                let a0 = (s as f32 / sides as f32) * core::f32::consts::TAU;
                let a1 = ((s + 1) as f32 / sides as f32) * core::f32::consts::TAU;
                let p0 = ring_pt(t0, a0);
                let p1 = ring_pt(t0, a1);
                let p2 = ring_pt(t1, a1);
                let p3 = ring_pt(t1, a0);
                if r_idx + 1 == rings {
                    let tip = ring_pt(1.0, 0.0);
                    self.push_tri(p1, p0, tip, [1.0, t0], [0.0, t0], [0.5, 1.0], col_top);
                } else {
                    self.push_quad(p1, p0, p3, p2, [0.5, 0.5], col);
                }
            }
        }
    }

    /// Rounded dome cap (for sculpted pauldrons and helm crowns).
    #[allow(clippy::too_many_arguments)]
    pub fn push_dome(
        &mut self,
        center: [f32; 3],
        rx: f32,
        ry: f32,
        rz: f32,
        rings: usize,
        segs: usize,
        col: [u8; 4],
    ) {
        let pt = |phi: f32, th: f32| -> ([f32; 3], [f32; 3]) {
            let cp = phi.cos();
            let sp = phi.sin();
            let (ct, st) = (th.cos(), th.sin());
            let p = [
                center[0] + rx * cp * ct,
                center[1] + ry * sp,
                center[2] + rz * cp * st,
            ];
            let n = norm3([cp * ct / rx, sp / ry, cp * st / rz]);
            (p, n)
        };
        for r in 0..rings {
            let p0 = (r as f32 / rings as f32) * core::f32::consts::FRAC_PI_2;
            let p1 = ((r + 1) as f32 / rings as f32) * core::f32::consts::FRAC_PI_2;
            for s in 0..segs {
                let t0 = (s as f32 / segs as f32) * core::f32::consts::TAU;
                let t1 = ((s + 1) as f32 / segs as f32) * core::f32::consts::TAU;
                let (v0, n0) = pt(p0, t0);
                let (v1, n1) = pt(p0, t1);
                let (v2, n2) = pt(p1, t1);
                let (v3, n3) = pt(p1, t0);
                let base = self.verts.len() as u32;
                self.verts.extend_from_slice(&[
                    Vertex3D::with_color(v0, n0, [0.0, 0.0], col),
                    Vertex3D::with_color(v1, n1, [1.0, 0.0], col),
                    Vertex3D::with_color(v2, n2, [1.0, 1.0], col),
                    Vertex3D::with_color(v3, n3, [0.0, 1.0], col),
                ]);
                self.idxs
                    .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
            }
        }
    }

    /// Continuous multi-segment draped cloak with sinusoidal fabric pleats/folds.
    pub fn push_cloak_mesh(&mut self) {
        let rows = 10usize;
        let cols = 12usize;
        let pt = |u: f32, v: f32| -> ([f32; 3], [u8; 4]) {
            let s = u * 2.0 - 1.0;
            let width = 0.30 + v * 0.27;
            let fold = (s * core::f32::consts::PI * 2.5).cos() * (0.018 + v * 0.055);
            let x = s * width + v * 0.06 * (v * 1.4).sin();
            let y = 1.66 - v * 1.30 + (v * 2.1).sin() * 0.04;
            let z = 0.18 + v * 0.56 + v * v * 0.24 + fold;
            let shade = 0.62 + 0.38 * (0.5 + 0.5 * (s * core::f32::consts::PI * 2.5).cos());
            let c = [
                (235.0 * shade * (1.0 - v * 0.22)) as u8,
                (44.0 * shade * (1.0 - v * 0.25)) as u8,
                (54.0 * shade * (1.0 - v * 0.20)) as u8,
                255,
            ];
            ([x, y, z], c)
        };
        for r in 0..rows {
            let v0 = r as f32 / rows as f32;
            let v1 = (r + 1) as f32 / rows as f32;
            for c in 0..cols {
                let u0 = c as f32 / cols as f32;
                let u1 = (c + 1) as f32 / cols as f32;
                let (p0, col) = pt(u0, v0);
                let (p1, _) = pt(u1, v0);
                let (p2, _) = pt(u1, v1);
                let (p3, _) = pt(u0, v1);
                self.push_quad(p0, p1, p2, p3, [0.5, 0.5], col);
            }
        }
    }
}
