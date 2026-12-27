//! Softened radial gravity wells / force fields with zero-singularity safety.

use crate::body::{BodyType, RigidBody2D};
use crate::shape::{finite2, sub};

/// Stable handle referencing a gravity well inside a [`crate::PhysicsWorld2D`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WellId(pub u32);

/// Minimum softening epsilon ensuring `r == 0` never divides by zero.
pub const MIN_SOFTENING_EPS: f32 = 1e-3;

/// Radial attenuation law for a [`GravityWell2D`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Falloff {
    #[default]
    /// Inverse square variant.
    InverseSquare,
    /// Linear variant.
    Linear,
}

/// Radial attractor (positive `strength`) or repulsor (negative `strength`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GravityWell2D {
    /// Identifier.
    pub id: WellId,
    /// Position.
    pub pos: [f32; 2],
    /// Strength.
    pub strength: f32,
    /// Softening eps.
    pub softening_eps: f32,
    /// Maximum influence radius (`<= 0` means infinite range).
    pub max_radius: f32,
    /// Falloff.
    pub falloff: Falloff,
}

impl GravityWell2D {
    /// Create a new instance.
    pub fn new(
        id: WellId,
        pos: [f32; 2],
        strength: f32,
        softening_eps: f32,
        max_radius: f32,
        falloff: Falloff,
    ) -> Self {
        let eps = if softening_eps.is_finite() {
            softening_eps.max(MIN_SOFTENING_EPS)
        } else {
            MIN_SOFTENING_EPS
        };
        let radius = if max_radius.is_finite() {
            max_radius
        } else {
            0.0
        };
        Self {
            id,
            pos,
            strength,
            softening_eps: eps,
            max_radius: radius,
            falloff,
        }
    }
}

/// Applies the radial force induced by `well` onto `body` (dynamic bodies only).
pub fn apply_gravity_well(well: &GravityWell2D, body: &mut RigidBody2D) {
    if body.body_type != BodyType::Dynamic
        || !finite2(well.pos)
        || !well.strength.is_finite()
        || !body.mass.is_finite()
        || body.mass <= 0.0
    {
        return;
    }
    let eps = if well.softening_eps.is_finite() {
        well.softening_eps.max(MIN_SOFTENING_EPS)
    } else {
        MIN_SOFTENING_EPS
    };
    let d = sub(well.pos, body.world_center_of_mass());
    let r_sq = d[0] * d[0] + d[1] * d[1];
    let r = libm::sqrtf(r_sq);
    if !r.is_finite()
        || !well.max_radius.is_finite()
        || (well.max_radius > 0.0 && r > well.max_radius)
    {
        return;
    }
    let dir_len = libm::sqrtf(r_sq + eps * eps);
    if !dir_len.is_finite() || dir_len <= 0.0 {
        return;
    }
    let nx = d[0] / dir_len;
    let ny = d[1] / dir_len;
    let accel = match well.falloff {
        Falloff::InverseSquare => well.strength / (r_sq + eps * eps),
        Falloff::Linear => {
            if well.max_radius > 0.0 {
                well.strength * (1.0 - (r / well.max_radius).clamp(0.0, 1.0))
            } else {
                well.strength / (r + eps)
            }
        }
    };
    let fx = nx * accel * body.mass;
    let fy = ny * accel * body.mass;
    if fx.is_finite() && fy.is_finite() {
        body.apply_force([fx, fy]);
    }
}
