//! Deterministic SAT narrowphase for circle, box, and convex polygon pairs.

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::shape::{ColliderShape, MAX_POLY_VERTS, add, dot, sub};

/// One flattened contact point (normal points from `a` toward `b`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact2D {
    pub a: BodyId,
    pub b: BodyId,
    pub normal: [f32; 2],
    pub point: [f32; 2],
    pub penetration: f32,
}

/// Up to two contact points sharing a single collision normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactManifold {
    pub a: BodyId,
    pub b: BodyId,
    pub normal: [f32; 2],
    pub points: [[f32; 2]; 2],
    pub penetrations: [f32; 2],
    pub count: u8,
}

impl ContactManifold {
    fn single(a: BodyId, b: BodyId, normal: [f32; 2], point: [f32; 2], pen: f32) -> Option<Self> {
        let nlen = libm::sqrtf(normal[0] * normal[0] + normal[1] * normal[1]);
        if !nlen.is_finite() || nlen <= 1e-6 || !pen.is_finite() || pen <= 0.0 {
            return None;
        }
        let n = [normal[0] / nlen, normal[1] / nlen];
        if !point[0].is_finite() || !point[1].is_finite() {
            return None;
        }
        Some(Self {
            a,
            b,
            normal: n,
            points: [point, [0.0, 0.0]],
            penetrations: [pen, 0.0],
            count: 1,
        })
    }

    pub fn push_into(&self, out: &mut [Contact2D]) -> usize {
        let mut written = 0;
        for i in 0..(self.count as usize).min(2) {
            if written >= out.len() {
                break;
            }
            out[written] = Contact2D {
                a: self.a,
                b: self.b,
                normal: self.normal,
                point: self.points[i],
                penetration: self.penetrations[i],
            };
            written += 1;
        }
        written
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
    let pt = [
        a.pos[0] + normal[0] * (ra - pen * 0.5),
        a.pos[1] + normal[1] * (ra - pen * 0.5),
    ];
    ContactManifold::single(a.id, b.id, normal, pt, pen)
}

fn circle_poly(
    circle: &RigidBody2D,
    radius: f32,
    poly_body: &RigidBody2D,
    flip_ids: bool,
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
        let en = [edge[1] / len, -edge[0] / len]; // outward CCW normal
        let sep = dot(sub(circle.pos, p0), en);
        if sep > 0.0 {
            inside = false;
        } else if -sep < min_pen {
            min_pen = -sep;
            inside_normal = en;
        }
    }

    let (normal_poly_to_circle, pen, point) = if inside {
        (
            inside_normal,
            min_pen + radius,
            [
                circle.pos[0] - inside_normal[0] * radius,
                circle.pos[1] - inside_normal[1] * radius,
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

    if flip_ids {
        // Original order was (poly_body, circle): normal already points poly -> circle.
        ContactManifold::single(poly_body.id, circle.id, normal_poly_to_circle, point, pen)
    } else {
        // Original order was (circle, poly_body): invert to point circle -> poly.
        let inv = [-normal_poly_to_circle[0], -normal_poly_to_circle[1]];
        ContactManifold::single(circle.id, poly_body.id, inv, point, pen)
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
    let (mut pen, mut normal, inc_verts) = if pen_a <= pen_b {
        (pen_a, axis_a, &vb[..nb])
    } else {
        (pen_b, [-axis_b[0], -axis_b[1]], &va[..na])
    };
    let _ = (ref_a, ref_b);
    if dot(sub(b.pos, a.pos), normal) < 0.0 {
        normal = [-normal[0], -normal[1]];
    }
    if !pen.is_finite() || pen <= 0.0 {
        return None;
    }
    // Deepest support vertex on the incident polygon along -normal (or +normal).
    let dir = if pen_a <= pen_b {
        [-normal[0], -normal[1]]
    } else {
        normal
    };
    let mut best = inc_verts[0];
    let mut best_proj = dot(best, dir);
    let mut second = None;
    for &v in &inc_verts[1..] {
        let p = dot(v, dir);
        if p > best_proj + 1e-4 {
            best = v;
            best_proj = p;
            second = None;
        } else if (p - best_proj).abs() <= 2e-2 && second.is_none() {
            second = Some(v);
        }
    }
    if let Some(s) = second {
        pen = pen.max(0.0);
        let nlen = libm::sqrtf(dot(normal, normal));
        if nlen <= 1e-6 || !nlen.is_finite() {
            return None;
        }
        let n = [normal[0] / nlen, normal[1] / nlen];
        let _ = add(best, s);
        Some(ContactManifold {
            a: a.id,
            b: b.id,
            normal: n,
            points: [best, s],
            penetrations: [pen, pen],
            count: 2,
        })
    } else {
        ContactManifold::single(a.id, b.id, normal, best, pen)
    }
}

fn sat_min_axis(a: &[[f32; 2]], b: &[[f32; 2]]) -> Option<(f32, [f32; 2], usize)> {
    let mut min_overlap = f32::INFINITY;
    let mut best_axis = [0.0_f32, 1.0];
    let mut best_edge = 0usize;
    let n = a.len();
    for i in 0..n {
        let p0 = a[i];
        let p1 = a[(i + 1) % n];
        let edge = sub(p1, p0);
        let len = libm::hypotf(edge[0], edge[1]);
        if len <= 1e-6 || !len.is_finite() {
            continue;
        }
        let axis = [edge[1] / len, -edge[0] / len];
        let (min_a, max_a) = project(a, axis);
        let (min_b, max_b) = project(b, axis);
        let overlap = max_a.min(max_b) - min_a.max(min_b);
        if overlap <= 0.0 {
            return None;
        }
        if overlap < min_overlap {
            min_overlap = overlap;
            best_axis = axis;
            best_edge = i;
        }
    }
    if min_overlap.is_finite() {
        Some((min_overlap, best_axis, best_edge))
    } else {
        None
    }
}

fn project(verts: &[[f32; 2]], axis: [f32; 2]) -> (f32, f32) {
    let mut min = dot(verts[0], axis);
    let mut max = min;
    for &v in &verts[1..] {
        let p = dot(v, axis);
        min = min.min(p);
        max = max.max(p);
    }
    (min, max)
}
