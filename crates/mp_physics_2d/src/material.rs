//! Physical materials and multi-material composite mass/inertia composition.

use mp_core::geom::density_weighted_centroid;

use crate::shape::{ColliderShape, ConvexPolygon2D, add, cross, dot, finite2, sub};

/// Surface and density properties for a rigid body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material2D {
    pub density: f32,
    pub restitution: f32,
    pub friction: f32,
}

impl Default for Material2D {
    fn default() -> Self {
        Self {
            density: 1.0,
            restitution: 0.2,
            friction: 0.4,
        }
    }
}

impl Material2D {
    pub fn sanitized(self) -> Option<Self> {
        if !self.density.is_finite() || self.density <= 0.0 {
            return None;
        }
        let restitution = if self.restitution.is_finite() {
            self.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let friction = if self.friction.is_finite() {
            self.friction.max(0.0)
        } else {
            0.0
        };
        Some(Self {
            density: self.density,
            restitution,
            friction,
        })
    }
}

/// One sub-shape contribution for [`composite_body_properties`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialPiece {
    pub shape: ColliderShape,
    pub offset: [f32; 2],
    pub density: f32,
}

/// Combined mass, moment of inertia (about centroid), and centroid offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompositeProperties {
    pub mass: f32,
    pub inertia: f32,
    pub centroid: [f32; 2],
}

/// Computes combined mass, centroid, and parallel-axis inertia from pieces.
pub fn composite_body_properties(pieces: &[MaterialPiece]) -> Option<CompositeProperties> {
    if pieces.is_empty() {
        return None;
    }
    let mut total_mass = 0.0_f32;
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    for p in pieces {
        if !p.density.is_finite() || p.density <= 0.0 || !finite2(p.offset) {
            return None;
        }
        if p.shape.validate().is_err() {
            return None;
        }
        let m = p.shape.area() * p.density;
        if !m.is_finite() || m <= 0.0 {
            return None;
        }
        total_mass += m;
        let piece_com = add(p.offset, p.shape.centroid());
        cx += m * piece_com[0];
        cy += m * piece_com[1];
    }
    if !total_mass.is_finite() || total_mass <= 0.0 {
        return None;
    }
    let centroid = [cx / total_mass, cy / total_mass];
    let mut inertia = 0.0_f32;
    for p in pieces {
        let m = p.shape.area() * p.density;
        let i_local = p.shape.unit_inertia() * p.density;
        let piece_com = add(p.offset, p.shape.centroid());
        let dx = piece_com[0] - centroid[0];
        let dy = piece_com[1] - centroid[1];
        inertia += i_local + m * (dx * dx + dy * dy);
    }
    if !inertia.is_finite() || inertia <= 0.0 || !finite2(centroid) {
        return None;
    }
    Some(CompositeProperties {
        mass: total_mass,
        inertia,
        centroid,
    })
}

/// Computes mass, centroid-relative inertia, and density-weighted centroid for
/// a convex polygon via per-triangle fan integration and the parallel-axis theorem.
pub fn polygon_density_properties(
    poly: &ConvexPolygon2D,
    vertex_densities: &[f32],
) -> Option<CompositeProperties> {
    let verts = poly.vertices();
    if vertex_densities.len() != verts.len()
        || vertex_densities.iter().any(|d| !d.is_finite() || *d <= 0.0)
    {
        return None;
    }
    let centroid = density_weighted_centroid(verts, vertex_densities)?;
    let v0 = verts[0];
    let d0 = vertex_densities[0];
    let mut mass = 0.0_f32;
    let mut inertia = 0.0_f32;
    for i in 1..(verts.len() - 1) {
        let (v1, v2) = (verts[i], verts[i + 1]);
        let tri_area = 0.5 * cross(sub(v1, v0), sub(v2, v0)).abs();
        let tri_density = (d0 + vertex_densities[i] + vertex_densities[i + 1]) / 3.0;
        let m_t = tri_area * tri_density;
        let tri_com = [(v0[0] + v1[0] + v2[0]) / 3.0, (v0[1] + v1[1] + v2[1]) / 3.0];
        let r0 = sub(v0, tri_com);
        let r1 = sub(v1, tri_com);
        let r2 = sub(v2, tri_com);
        let i_com_t = (m_t / 12.0) * (dot(r0, r0) + dot(r1, r1) + dot(r2, r2));
        let d = sub(tri_com, centroid);
        mass += m_t;
        inertia += i_com_t + m_t * dot(d, d);
    }
    if !mass.is_finite() || mass <= 0.0 || !inertia.is_finite() || inertia <= 0.0 {
        return None;
    }
    Some(CompositeProperties {
        mass,
        inertia,
        centroid,
    })
}
