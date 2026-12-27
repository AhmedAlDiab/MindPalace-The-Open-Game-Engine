//! Deterministic SAT narrowphase with reference-face clipping for 2D shapes.

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::clip::clip_poly_poly;
use crate::shape::{ColliderShape, MAX_POLY_VERTS, dot, sub};

/// One flattened contact point (normal points from `a` toward `b`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact2D {
    /// A.
    pub a: BodyId,
    /// B.
    pub b: BodyId,
    /// Normal.
    pub normal: [f32; 2],
    /// Point.
    pub point: [f32; 2],
    /// Local a.
    pub local_a: [f32; 2],
    /// Local b.
    pub local_b: [f32; 2],
    /// Penetration.
    pub penetration: f32,
    /// Normal impulse.
    pub normal_impulse: f32,
    /// Tangent impulse.
    pub tangent_impulse: f32,
    /// Bounce bias.
    pub bounce_bias: f32,
}

/// Up to two contact points sharing a single collision normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactManifold {
    /// A.
    pub a: BodyId,
    /// B.
    pub b: BodyId,
    /// Normal.
    pub normal: [f32; 2],
    /// Points.
    pub points: [[f32; 2]; 2],
    /// Local a.
    pub local_a: [[f32; 2]; 2],
    /// Local b.
    pub local_b: [[f32; 2]; 2],
    /// Penetrations.
    pub penetrations: [f32; 2],
    /// Count.
    pub count: u8,
}

impl ContactManifold {
    fn single(
        a: &RigidBody2D,
        b: &RigidBody2D,
        normal: [f32; 2],
        pt_a: [f32; 2],
        pt_b: [f32; 2],
        pen: f32,
    ) -> Option<Self> {
        let nlen = libm::sqrtf(normal[0] * normal[0] + normal[1] * normal[1]);
        if !nlen.is_finite() || nlen <= 1e-6 || !pen.is_finite() || pen <= 0.0 {
            return None;
        }
        let n = [normal[0] / nlen, normal[1] / nlen];
        if !pt_a[0].is_finite()
            || !pt_a[1].is_finite()
            || !pt_b[0].is_finite()
            || !pt_b[1].is_finite()
        {
            return None;
        }
        let point = [(pt_a[0] + pt_b[0]) * 0.5, (pt_a[1] + pt_b[1]) * 0.5];
        Some(Self {
            a: a.id,
            b: b.id,
            normal: n,
            points: [point, [0.0, 0.0]],
            local_a: [a.local_point(pt_a), [0.0, 0.0]],
            local_b: [b.local_point(pt_b), [0.0, 0.0]],
            penetrations: [pen, 0.0],
            count: 1,
        })
    }

    /// Push into.
    pub fn push_into(&self, out: &mut [Contact2D]) -> usize {
        let needed = (self.count as usize).min(2);
        if out.len() < needed {
            return 0;
        }
        for (i, dst) in out.iter_mut().enumerate().take(needed) {
            *dst = Contact2D {
                a: self.a,
                b: self.b,
                normal: self.normal,
                point: self.points[i],
                local_a: self.local_a[i],
                local_b: self.local_b[i],
                penetration: self.penetrations[i],
                normal_impulse: 0.0,
                tangent_impulse: 0.0,
                bounce_bias: 0.0,
            };
        }
        needed
    }
}

/// Computes a deterministic contact manifold for `(a, b)`. Skips static-static pairs.
pub fn collide_bodies(a: &RigidBody2D, b: &RigidBody2D) -> Option<ContactManifold> {
    if a.body_type == BodyType::Static && b.body_type == BodyType::Static {
        return None;
    }
    match (a.shape, b.shape) {
        (ColliderShape::Circle { radius: ra }, ColliderShape::Circle { radius: rb }) => {
            circle_circle(a, ra, b, rb)
        }
        (ColliderShape::Circle { radius: ra }, _) => circle_poly(a, ra, b, false),
        (_, ColliderShape::Circle { radius: rb }) => circle_poly(b, rb, a, true),
        _ => poly_poly(a, b),
    }
}

fn circle_circle(a: &RigidBody2D, ra: f32, b: &RigidBody2D, rb: f32) -> Option<ContactManifold> {
    let d = sub(b.pos, a.pos);
    let dist_sq = dot(d, d);
    let r_sum = ra + rb;
    if !dist_sq.is_finite() || dist_sq >= r_sum * r_sum {
        return None;
    }
    let dist = libm::sqrtf(dist_sq);
    let (normal, pen) = if dist > 1e-6 {
        ([d[0] / dist, d[1] / dist], r_sum - dist)
    } else {
        ([1.0, 0.0], r_sum)
    };
    let pt_a = [a.pos[0] + normal[0] * ra, a.pos[1] + normal[1] * ra];
    let pt_b = [b.pos[0] - normal[0] * rb, b.pos[1] - normal[1] * rb];
    ContactManifold::single(a, b, normal, pt_a, pt_b, pen)
}

fn circle_poly(
    circle: &RigidBody2D,
    radius: f32,
    poly_body: &RigidBody2D,
    poly_is_a: bool,
) -> Option<ContactManifold> {
    let mut verts = [[0.0_f32; 2]; MAX_POLY_VERTS];
    let n = poly_body
        .shape
        .world_polygon_into(poly_body.pos, poly_body.rot, &mut verts);
    if n < 3 {
        return None;
    }
    let mut best_dist_sq = f32::INFINITY;
    let mut closest = verts[0];
    let mut inside = true;
    let mut min_pen = f32::INFINITY;
    let mut inside_normal = [0.0_f32, 1.0];

    for i in 0..n {
        let p0 = verts[i];
        let p1 = verts[(i + 1) % n];
        let edge = sub(p1, p0);
        let len_sq = dot(edge, edge);
        if len_sq <= 1e-12 {
            continue;
        }
        let t = (dot(sub(circle.pos, p0), edge) / len_sq).clamp(0.0, 1.0);
        let proj = [p0[0] + edge[0] * t, p0[1] + edge[1] * t];
        let diff = sub(circle.pos, proj);
        let d_sq = dot(diff, diff);
        if d_sq < best_dist_sq {
            best_dist_sq = d_sq;
            closest = proj;
        }
        let len = libm::sqrtf(len_sq);
        let en = [edge[1] / len, -edge[0] / len];
        let sep = dot(sub(circle.pos, p0), en);
        if sep > 0.0 {
            inside = false;
        } else if -sep < min_pen {
            min_pen = -sep;
            inside_normal = en;
        }
    }

    let (n_p2c, pen, pt_poly) = if inside {
        (
            inside_normal,
            min_pen + radius,
            [
                circle.pos[0] + inside_normal[0] * min_pen,
                circle.pos[1] + inside_normal[1] * min_pen,
            ],
        )
    } else {
        if best_dist_sq >= radius * radius {
            return None;
        }
        let dist = libm::sqrtf(best_dist_sq);
        let diff = sub(circle.pos, closest);
        let nrm = if dist > 1e-6 {
            [diff[0] / dist, diff[1] / dist]
        } else {
            inside_normal
        };
        (nrm, radius - dist, closest)
    };
    let pt_circle = [
        circle.pos[0] - n_p2c[0] * radius,
        circle.pos[1] - n_p2c[1] * radius,
    ];
    if poly_is_a {
        ContactManifold::single(poly_body, circle, n_p2c, pt_poly, pt_circle, pen)
    } else {
        let inv = [-n_p2c[0], -n_p2c[1]];
        ContactManifold::single(circle, poly_body, inv, pt_circle, pt_poly, pen)
    }
}

fn poly_poly(a: &RigidBody2D, b: &RigidBody2D) -> Option<ContactManifold> {
    let mut va = [[0.0_f32; 2]; MAX_POLY_VERTS];
    let mut vb = [[0.0_f32; 2]; MAX_POLY_VERTS];
    let na = a.shape.world_polygon_into(a.pos, a.rot, &mut va);
    let nb = b.shape.world_polygon_into(b.pos, b.rot, &mut vb);
    if na < 3 || nb < 3 {
        return None;
    }
    let (pen_a, axis_a, ref_a) = sat_min_axis(&va[..na], &vb[..nb])?;
    let (pen_b, axis_b, ref_b) = sat_min_axis(&vb[..nb], &va[..na])?;
    // Small bias favors A's reference face for deterministic resting stacks.
    let (primary, fallback) = if pen_a <= pen_b + 1e-4 {
        ((ref_a, axis_a, true), (ref_b, axis_b, false))
    } else {
        ((ref_b, axis_b, false), (ref_a, axis_a, true))
    };
    // Try primary and secondary minimum-penetration faces first, then every
    // remaining overlapping face (`§12 S5`) so overlapping boxes always clip.
    let clipped = clip_poly_poly(&va[..na], &vb[..nb], primary.0, primary.1, primary.2)
        .or_else(|| clip_poly_poly(&va[..na], &vb[..nb], fallback.0, fallback.1, fallback.2))
        .or_else(|| clip_any_face(&va[..na], &vb[..nb], primary, fallback))?;
    let (normal, clipped, count) = clipped;
    let mut points = [[0.0_f32; 2]; 2];
    let mut local_a = [[0.0_f32; 2]; 2];
    let mut local_b = [[0.0_f32; 2]; 2];
    let mut penetrations = [0.0_f32; 2];
    for i in 0..count as usize {
        let cp = clipped[i];
        points[i] = [
            (cp.pt_a[0] + cp.pt_b[0]) * 0.5,
            (cp.pt_a[1] + cp.pt_b[1]) * 0.5,
        ];
        local_a[i] = a.local_point(cp.pt_a);
        local_b[i] = b.local_point(cp.pt_b);
        penetrations[i] = cp.pen;
    }
    Some(ContactManifold {
        a: a.id,
        b: b.id,
        normal,
        points,
        local_a,
        local_b,
        penetrations,
        count,
    })
}

fn sat_min_axis(a: &[[f32; 2]], b: &[[f32; 2]]) -> Option<(f32, [f32; 2], usize)> {
    let mut best_sep = f32::NEG_INFINITY;
    let mut best_axis = [0.0_f32, 1.0];
    let mut best_edge = 0usize;
    for i in 0..a.len() {
        let p0 = a[i];
        let p1 = a[(i + 1) % a.len()];
        let edge = sub(p1, p0);
        let len = libm::hypotf(edge[0], edge[1]);
        if len <= 1e-6 || !len.is_finite() {
            continue;
        }
        let axis = [edge[1] / len, -edge[0] / len];
        let face_d = dot(p0, axis);
        let min_b = b.iter().fold(f32::INFINITY, |m, &v| m.min(dot(v, axis)));
        let sep = min_b - face_d;
        if sep >= 0.0 {
            return None;
        }
        if sep > best_sep {
            best_sep = sep;
            best_axis = axis;
            best_edge = i;
        }
    }
    best_sep
        .is_finite()
        .then_some((-best_sep, best_axis, best_edge))
}

fn clip_any_face(
    va: &[[f32; 2]],
    vb: &[[f32; 2]],
    primary: (usize, [f32; 2], bool),
    fallback: (usize, [f32; 2], bool),
) -> Option<([f32; 2], [crate::clip::ClippedPoint; 2], u8)> {
    let mut cands = [(0.0_f32, 0usize, [0.0_f32; 2], false); MAX_POLY_VERTS * 2];
    let mut len = 0usize;
    for (ref_v, inc_v, is_a) in [(va, vb, true), (vb, va, false)] {
        for i in 0..ref_v.len() {
            if (is_a == primary.2 && i == primary.0) || (is_a == fallback.2 && i == fallback.0) {
                continue;
            }
            let e = sub(ref_v[(i + 1) % ref_v.len()], ref_v[i]);
            let elen = libm::hypotf(e[0], e[1]);
            if elen <= 1e-6 || !elen.is_finite() {
                continue;
            }
            let axis = [e[1] / elen, -e[0] / elen];
            let sep = inc_v
                .iter()
                .fold(f32::INFINITY, |m, &v| m.min(dot(v, axis)))
                - dot(ref_v[i], axis);
            if sep < 0.0 && len < cands.len() {
                cands[len] = (-sep, i, axis, is_a);
                len += 1;
            }
        }
    }
    cands[..len].sort_by_key(|&(pen, idx, _, is_a)| (pen.to_bits(), !is_a, idx));
    cands[..len]
        .iter()
        .find_map(|&(_, idx, axis, is_a)| clip_poly_poly(va, vb, idx, axis, is_a))
}
