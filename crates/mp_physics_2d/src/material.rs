//! Physical materials and multi-material composite mass/inertia composition.

use mp_core::geom::density_weighted_centroid;

use crate::shape::{ColliderShape, ConvexPolygon2D, add, cross, dot, finite2, sub};

/// Surface and density properties for a rigid body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material2D {
    /// Density.
    pub density: f32,
    /// Restitution.
    pub restitution: f32,
    /// Friction.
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
    /// Sanitized.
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

/// Symmetric combine rule for pairwise friction and restitution (`P13`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CombineRule {
    #[default]
    /// Average variant.
    Average,
    /// Minimum variant.
    Min,
    /// Maximum variant.
    Max,
    /// Multiply variant.
    Multiply,
    /// Geometric mean variant.
    GeometricMean,
}

impl CombineRule {
    /// Order-independent rule resolution (`resolve(a, b) == resolve(b, a)`).
    ///
    /// Higher-priority rules override lower-priority ones:
    /// `Max > Multiply > Min > GeometricMean > Average`.
    pub const fn resolve(a: Self, b: Self) -> Self {
        const fn rank(r: CombineRule) -> u8 {
            match r {
                CombineRule::Average => 0,
                CombineRule::GeometricMean => 1,
                CombineRule::Min => 2,
                CombineRule::Multiply => 3,
                CombineRule::Max => 4,
            }
        }
        if rank(a) >= rank(b) { a } else { b }
    }

    /// Combines two finite scalar properties using this rule.
    pub fn combine(self, a: f32, b: f32) -> f32 {
        let va = if a.is_finite() { a.max(0.0) } else { 0.0 };
        let vb = if b.is_finite() { b.max(0.0) } else { 0.0 };
        let out = match self {
            Self::Average => (va + vb) * 0.5,
            Self::Min => va.min(vb),
            Self::Max => va.max(vb),
            Self::Multiply => va * vb,
            Self::GeometricMean => libm::sqrtf((va * vb).max(0.0)),
        };
        if out.is_finite() { out } else { 0.0 }
    }
}

/// Stable handle referencing a shared material slot inside [`MaterialTable`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MaterialId(pub u16);

/// Maximum shared materials stored inside a [`MaterialTable`].
pub const MAX_MATERIALS: usize = 64;

/// Shared physical material paired with explicit combine rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedMaterial {
    /// Material.
    pub material: Material2D,
    /// Friction combine.
    pub friction_combine: CombineRule,
    /// Restitution combine.
    pub restitution_combine: CombineRule,
}

impl From<Material2D> for SharedMaterial {
    fn from(material: Material2D) -> Self {
        Self {
            material,
            friction_combine: CombineRule::GeometricMean,
            restitution_combine: CombineRule::Min,
        }
    }
}

impl SharedMaterial {
    /// Sanitized.
    pub fn sanitized(self) -> Option<Self> {
        Some(Self {
            material: self.material.sanitized()?,
            friction_combine: self.friction_combine,
            restitution_combine: self.restitution_combine,
        })
    }
}

/// Fixed-capacity shared material table (`0` heap allocations).
#[derive(Clone, Copy, Debug)]
pub struct MaterialTable {
    slots: [Option<SharedMaterial>; MAX_MATERIALS],
}

impl Default for MaterialTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MaterialTable {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_MATERIALS],
        }
    }

    /// Add.
    pub fn add(&mut self, material: SharedMaterial) -> Option<MaterialId> {
        let sanitized = material.sanitized()?;
        let idx = self.slots.iter().position(Option::is_none)?;
        self.slots[idx] = Some(sanitized);
        Some(MaterialId(idx as u16))
    }

    /// Set.
    pub fn set(&mut self, id: MaterialId, material: SharedMaterial) -> bool {
        let Some(sanitized) = material.sanitized() else {
            return false;
        };
        let Some(slot) = self.slots.get_mut(id.0 as usize) else {
            return false;
        };
        *slot = Some(sanitized);
        true
    }

    /// Get.
    pub fn get(&self, id: MaterialId) -> Option<SharedMaterial> {
        self.slots.get(id.0 as usize).copied().flatten()
    }

    /// Remove.
    pub fn remove(&mut self, id: MaterialId) -> bool {
        let Some(slot) = self.slots.get_mut(id.0 as usize) else {
            return false;
        };
        slot.take().is_some()
    }
}

/// One sub-shape contribution for [`composite_body_properties`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialPiece {
    /// Shape.
    pub shape: ColliderShape,
    /// Offset.
    pub offset: [f32; 2],
    /// Density.
    pub density: f32,
}

/// Combined mass, moment of inertia (about centroid), and centroid offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompositeProperties {
    /// Mass.
    pub mass: f32,
    /// Inertia.
    pub inertia: f32,
    /// Centroid.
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
