//! Validated 2D collider shapes (`Circle`, `Box`, and CCW `ConvexPolygon2D`).

use mp_core::geom::signed_area;
use mp_core::{Aabb2d, sin_cos_rad};

/// Maximum vertices allowed in a [`ConvexPolygon2D`].
pub const MAX_POLY_VERTS: usize = 16;

/// Errors returned when constructing invalid collider shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeError {
    /// Non finite variant.
    NonFinite,
    /// Non positive variant.
    NonPositive,
    /// Too few vertices variant.
    TooFewVertices,
    /// Too many vertices variant.
    TooManyVertices,
    /// Degenerate area variant.
    DegenerateArea,
    /// Non convex variant.
    NonConvex,
}

pub(crate) use crate::vec2::{
    add, cross, dot, finite2, inv_rotate, rotate, segments_intersect, sub,
};

/// Fixed-capacity CCW-canonicalized convex polygon (`3..=16` vertices).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConvexPolygon2D {
    verts: [[f32; 2]; MAX_POLY_VERTS],
    len: usize,
}

impl ConvexPolygon2D {
    /// Builds a CCW convex polygon from `verts`, rejecting non-finite,
    /// `< 3` / `> 16`, degenerate-area, or non-convex inputs.
    pub fn new(verts: &[[f32; 2]]) -> Result<Self, ShapeError> {
        if verts.len() < 3 {
            return Err(ShapeError::TooFewVertices);
        }
        if verts.len() > MAX_POLY_VERTS {
            return Err(ShapeError::TooManyVertices);
        }
        if verts.iter().any(|&v| !finite2(v)) {
            return Err(ShapeError::NonFinite);
        }
        let area = signed_area(verts);
        if !area.is_finite() || area.abs() <= 1e-6 {
            return Err(ShapeError::DegenerateArea);
        }
        let mut out = [[0.0_f32; 2]; MAX_POLY_VERTS];
        let n = verts.len();
        if area < 0.0 {
            for (i, &v) in verts.iter().rev().enumerate() {
                out[i] = v;
            }
        } else {
            out[..n].copy_from_slice(verts);
        }
        // Verify strict CCW convexity.
        let mut pos_turns = 0usize;
        for i in 0..n {
            let a = out[i];
            let b = out[(i + 1) % n];
            let c = out[(i + 2) % n];
            let cr = cross(sub(b, a), sub(c, b));
            if cr < -1e-5 {
                return Err(ShapeError::NonConvex);
            }
            if cr > 1e-6 {
                pos_turns += 1;
            }
        }
        if pos_turns < 3 {
            return Err(ShapeError::DegenerateArea);
        }
        // Reject self-crossing star polygons: every vertex must lie on or left of every edge.
        for i in 0..n {
            let a = out[i];
            let b = out[(i + 1) % n];
            let edge = sub(b, a);
            for (k, &v) in out[..n].iter().enumerate() {
                if k == i || k == (i + 1) % n {
                    continue;
                }
                if cross(edge, sub(v, a)) < -1e-5 {
                    return Err(ShapeError::NonConvex);
                }
            }
        }
        // Reject rings whose non-adjacent edges cross or touch (double-wound / star rings).
        for i in 0..n {
            for j in (i + 2)..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                if segments_intersect(out[i], out[(i + 1) % n], out[j], out[(j + 1) % n]) {
                    return Err(ShapeError::NonConvex);
                }
            }
        }
        Ok(Self { verts: out, len: n })
    }

    /// Creates a centered axis-aligned rectangle as a 4-vertex CCW polygon.
    pub fn from_box(half_w: f32, half_h: f32) -> Result<Self, ShapeError> {
        if !half_w.is_finite() || !half_h.is_finite() {
            return Err(ShapeError::NonFinite);
        }
        if half_w <= 0.0 || half_h <= 0.0 {
            return Err(ShapeError::NonPositive);
        }
        Self::new(&[
            [-half_w, -half_h],
            [half_w, -half_h],
            [half_w, half_h],
            [-half_w, half_h],
        ])
    }

    /// Vertices.
    pub fn vertices(&self) -> &[[f32; 2]] {
        &self.verts[..self.len]
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Area.
    pub fn area(&self) -> f32 {
        signed_area(self.vertices()).abs()
    }

    /// Signed-area centroid of the polygon in local coordinates.
    pub fn centroid(&self) -> [f32; 2] {
        let v = self.vertices();
        let n = v.len();
        let mut two_area = 0.0_f32;
        let mut cx = 0.0_f32;
        let mut cy = 0.0_f32;
        for i in 0..n {
            let p0 = v[i];
            let p1 = v[(i + 1) % n];
            let cr = cross(p0, p1);
            two_area += cr;
            cx += (p0[0] + p1[0]) * cr;
            cy += (p0[1] + p1[1]) * cr;
        }
        if two_area.abs() <= 1e-8 || !two_area.is_finite() {
            let inv = 1.0 / n as f32;
            let (mut sx, mut sy) = (0.0_f32, 0.0_f32);
            for p in v {
                sx += p[0];
                sy += p[1];
            }
            return [sx * inv, sy * inv];
        }
        let inv = 1.0 / (3.0 * two_area);
        [cx * inv, cy * inv]
    }

    /// Second moment of area per unit mass about the polygon's own centroid.
    pub fn unit_inertia(&self) -> f32 {
        let v = self.vertices();
        let n = v.len();
        let c = self.centroid();
        let mut num = 0.0_f32;
        let mut den = 0.0_f32;
        for i in 0..n {
            let q0 = sub(v[i], c);
            let q1 = sub(v[(i + 1) % n], c);
            let cr = cross(q0, q1);
            num += cr * (dot(q0, q0) + dot(q0, q1) + dot(q1, q1));
            den += cr;
        }
        if den.abs() <= 1e-8 || !den.is_finite() {
            0.0
        } else {
            (num / (6.0 * den)).max(0.0)
        }
    }
}

/// Supported rigid-body collider shapes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    /// Circle collider variant.
    Circle {
        /// Radius.
        radius: f32,
    },
    /// Axis-aligned box collider variant.
    Box {
        /// Half extents.
        half_extents: [f32; 2],
    },
    /// Convex polygon variant.
    ConvexPolygon(ConvexPolygon2D),
}

impl ColliderShape {
    /// Validate.
    pub fn validate(&self) -> Result<(), ShapeError> {
        match *self {
            Self::Circle { radius } => {
                if !radius.is_finite() {
                    Err(ShapeError::NonFinite)
                } else if radius <= 0.0 {
                    Err(ShapeError::NonPositive)
                } else {
                    Ok(())
                }
            }
            Self::Box {
                half_extents: [hw, hh],
            } => {
                if !hw.is_finite() || !hh.is_finite() {
                    Err(ShapeError::NonFinite)
                } else if hw <= 0.0 || hh <= 0.0 {
                    Err(ShapeError::NonPositive)
                } else {
                    Ok(())
                }
            }
            Self::ConvexPolygon(poly) => {
                let _ = ConvexPolygon2D::new(poly.vertices())?;
                Ok(())
            }
        }
    }

    /// Area.
    pub fn area(&self) -> f32 {
        match *self {
            Self::Circle { radius } => core::f32::consts::PI * radius * radius,
            Self::Box {
                half_extents: [hw, hh],
            } => 4.0 * hw * hh,
            Self::ConvexPolygon(poly) => poly.area(),
        }
    }

    /// Local center of mass of the shape.
    pub fn centroid(&self) -> [f32; 2] {
        match *self {
            Self::Circle { .. } | Self::Box { .. } => [0.0, 0.0],
            Self::ConvexPolygon(poly) => poly.centroid(),
        }
    }

    /// Rotational inertia per unit density (`I / density`) about the shape centroid.
    pub fn unit_inertia(&self) -> f32 {
        let a = self.area();
        match *self {
            Self::Circle { radius } => 0.5 * a * radius * radius,
            Self::Box {
                half_extents: [hw, hh],
            } => a * (4.0 * (hw * hw + hh * hh)) / 12.0,
            Self::ConvexPolygon(poly) => poly.unit_inertia() * a,
        }
    }

    /// Writes world-space polygon vertices into `out` and returns vertex count.
    /// Returns `0` for `Circle`.
    pub fn world_polygon_into(
        &self,
        pos: [f32; 2],
        rot: f32,
        out: &mut [[f32; 2]; MAX_POLY_VERTS],
    ) -> usize {
        let (sin, cos) = sin_cos_rad(rot);
        match *self {
            Self::Circle { .. } => 0,
            Self::Box {
                half_extents: [hw, hh],
            } => {
                let local = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
                for (i, v) in local.into_iter().enumerate() {
                    out[i] = add(pos, rotate(v, cos, sin));
                }
                4
            }
            Self::ConvexPolygon(poly) => {
                for (i, &v) in poly.vertices().iter().enumerate() {
                    out[i] = add(pos, rotate(v, cos, sin));
                }
                poly.len()
            }
        }
    }

    /// AABB.
    pub fn aabb(&self, pos: [f32; 2], rot: f32) -> Aabb2d {
        match *self {
            Self::Circle { radius } => Aabb2d::new(
                [pos[0] - radius, pos[1] - radius],
                [pos[0] + radius, pos[1] + radius],
            ),
            Self::Box { .. } | Self::ConvexPolygon(_) => {
                let mut buf = [[0.0_f32; 2]; MAX_POLY_VERTS];
                let n = self.world_polygon_into(pos, rot, &mut buf);
                let (mut min_x, mut min_y) = (buf[0][0], buf[0][1]);
                let (mut max_x, mut max_y) = (min_x, min_y);
                for &p in &buf[1..n] {
                    min_x = min_x.min(p[0]);
                    min_y = min_y.min(p[1]);
                    max_x = max_x.max(p[0]);
                    max_y = max_y.max(p[1]);
                }
                Aabb2d::new([min_x, min_y], [max_x, max_y])
            }
        }
    }
}
