//! Validated 2D collider shapes (`Circle`, `Box`, and CCW `ConvexPolygon2D`).

use mp_core::geom::signed_area;
use mp_core::{Aabb2d, sin_cos_rad};

/// Maximum vertices allowed in a [`ConvexPolygon2D`].
pub const MAX_POLY_VERTS: usize = 16;

/// Errors returned when constructing invalid collider shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeError {
    NonFinite,
    NonPositive,
    TooFewVertices,
    TooManyVertices,
    DegenerateArea,
    NonConvex,
}

#[inline]
pub(crate) fn finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

#[inline]
pub(crate) fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

#[inline]
pub(crate) fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
pub(crate) fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

#[inline]
pub(crate) fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

#[inline]
pub(crate) fn rotate(v: [f32; 2], cos: f32, sin: f32) -> [f32; 2] {
    [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos]
}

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

    pub fn vertices(&self) -> &[[f32; 2]] {
        &self.verts[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn area(&self) -> f32 {
        signed_area(self.vertices()).abs()
    }

    /// Second moment of area about the origin for unit density (`density = 1`).
    pub fn unit_inertia(&self) -> f32 {
        let v = self.vertices();
        let n = v.len();
        let mut num = 0.0_f32;
        let mut den = 0.0_f32;
        for i in 0..n {
            let p0 = v[i];
            let p1 = v[(i + 1) % n];
            let cr = cross(p0, p1).abs();
            num += cr * (dot(p0, p0) + dot(p0, p1) + dot(p1, p1));
            den += cr;
        }
        if den <= 1e-8 { 0.0 } else { num / (6.0 * den) }
    }
}

/// Supported rigid-body collider shapes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    Circle { radius: f32 },
    Box { half_extents: [f32; 2] },
    ConvexPolygon(ConvexPolygon2D),
}

impl ColliderShape {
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

    pub fn area(&self) -> f32 {
        match *self {
            Self::Circle { radius } => core::f32::consts::PI * radius * radius,
            Self::Box {
                half_extents: [hw, hh],
            } => 4.0 * hw * hh,
            Self::ConvexPolygon(poly) => poly.area(),
        }
    }

    /// Rotational inertia per unit density (`I / density`) about the shape origin.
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
