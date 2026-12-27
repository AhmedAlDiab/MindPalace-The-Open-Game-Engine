//! Rigid body representation and safe force/impulse application.

use mp_core::sin_cos_rad;

use crate::material::{CompositeProperties, Material2D, MaterialId};
use crate::shape::{ColliderShape, add, cross, finite2, inv_rotate, rotate, sub};

/// Stable handle referencing a body inside a physics world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId(pub u32);

/// Simulation mobility class of a [`RigidBody2D`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyType {
    #[default]
    Dynamic,
    Static,
    Kinematic,
}

/// Deterministic 2D rigid body state (`Copy`, zero heap fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigidBody2D {
    pub id: BodyId,
    pub body_type: BodyType,
    pub shape: ColliderShape,
    pub material: Material2D,
    /// Optional handle into [`crate::PhysicsWorld2D`]'s shared [`crate::MaterialTable`].
    pub material_id: Option<MaterialId>,
    pub pos: [f32; 2],
    pub rot: f32,
    /// Center of mass in body-local coordinates (`[0, 0]` for symmetric shapes).
    pub local_centroid: [f32; 2],
    pub vel: [f32; 2],
    pub ang_vel: f32,
    pub force: [f32; 2],
    pub torque: f32,
    pub mass: f32,
    pub inv_mass: f32,
    pub inertia: f32,
    pub inv_inertia: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub gravity_scale: f32,
}

impl RigidBody2D {
    /// Creates a dynamic rigid body, returning `None` for invalid shape, material, or pose.
    pub fn new_dynamic(
        id: BodyId,
        shape: ColliderShape,
        material: Material2D,
        pos: [f32; 2],
        rot: f32,
    ) -> Option<Self> {
        shape.validate().ok()?;
        let material = material.sanitized()?;
        if !finite2(pos) || !rot.is_finite() {
            return None;
        }
        let mass = shape.area() * material.density;
        let inertia = shape.unit_inertia() * material.density;
        if !mass.is_finite() || mass <= 0.0 || !inertia.is_finite() || inertia <= 0.0 {
            return None;
        }
        Some(Self {
            id,
            body_type: BodyType::Dynamic,
            shape,
            material,
            material_id: None,
            pos,
            rot,
            local_centroid: shape.centroid(),
            vel: [0.0, 0.0],
            ang_vel: 0.0,
            force: [0.0, 0.0],
            torque: 0.0,
            mass,
            inv_mass: 1.0 / mass,
            inertia,
            inv_inertia: 1.0 / inertia,
            linear_damping: 0.0,
            angular_damping: 0.0,
            gravity_scale: 1.0,
        })
    }

    /// Creates a dynamic body using precomputed [`CompositeProperties`].
    pub fn from_composite(
        id: BodyId,
        shape: ColliderShape,
        material: Material2D,
        props: CompositeProperties,
        pos: [f32; 2],
        rot: f32,
    ) -> Option<Self> {
        let mut body = Self::new_dynamic(id, shape, material, pos, rot)?;
        if !props.mass.is_finite()
            || props.mass <= 0.0
            || !props.inertia.is_finite()
            || props.inertia <= 0.0
            || !finite2(props.centroid)
        {
            return None;
        }
        body.local_centroid = props.centroid;
        body.mass = props.mass;
        body.inv_mass = 1.0 / props.mass;
        body.inertia = props.inertia;
        body.inv_inertia = 1.0 / props.inertia;
        Some(body)
    }

    /// Creates an immovable static body (zero inverse mass and inertia).
    pub fn new_static(
        id: BodyId,
        shape: ColliderShape,
        material: Material2D,
        pos: [f32; 2],
        rot: f32,
    ) -> Option<Self> {
        shape.validate().ok()?;
        let material = material.sanitized()?;
        if !finite2(pos) || !rot.is_finite() {
            return None;
        }
        Some(Self {
            id,
            body_type: BodyType::Static,
            shape,
            material,
            material_id: None,
            pos,
            rot,
            local_centroid: shape.centroid(),
            vel: [0.0, 0.0],
            ang_vel: 0.0,
            force: [0.0, 0.0],
            torque: 0.0,
            mass: 0.0,
            inv_mass: 0.0,
            inertia: 0.0,
            inv_inertia: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            gravity_scale: 0.0,
        })
    }

    /// Creates a kinematic body driven directly by velocity.
    pub fn new_kinematic(
        id: BodyId,
        shape: ColliderShape,
        material: Material2D,
        pos: [f32; 2],
        rot: f32,
    ) -> Option<Self> {
        let mut b = Self::new_static(id, shape, material, pos, rot)?;
        b.body_type = BodyType::Kinematic;
        Some(b)
    }

    pub fn with_material_id(mut self, id: MaterialId) -> Self {
        self.material_id = Some(id);
        self
    }

    pub fn apply_force(&mut self, f: [f32; 2]) {
        if self.body_type == BodyType::Dynamic && finite2(f) {
            self.force = add(self.force, f);
        }
    }

    pub fn apply_torque(&mut self, t: f32) {
        if self.body_type == BodyType::Dynamic && t.is_finite() {
            self.torque += t;
        }
    }

    pub fn apply_impulse_at(&mut self, impulse: [f32; 2], world_point: [f32; 2]) {
        if self.body_type != BodyType::Dynamic || !finite2(impulse) || !finite2(world_point) {
            return;
        }
        let r = sub(world_point, self.world_center_of_mass());
        self.vel[0] += impulse[0] * self.inv_mass;
        self.vel[1] += impulse[1] * self.inv_mass;
        self.ang_vel += cross(r, impulse) * self.inv_inertia;
    }

    pub fn clear_forces(&mut self) {
        self.force = [0.0, 0.0];
        self.torque = 0.0;
    }

    pub fn world_point(&self, local: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = sin_cos_rad(self.rot);
        add(self.pos, rotate(local, cos, sin))
    }

    pub fn local_point(&self, world: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = sin_cos_rad(self.rot);
        inv_rotate(sub(world, self.pos), cos, sin)
    }

    pub fn world_center_of_mass(&self) -> [f32; 2] {
        self.world_point(self.local_centroid)
    }

    pub fn velocity_at(&self, world_point: [f32; 2]) -> [f32; 2] {
        let r = sub(world_point, self.world_center_of_mass());
        [
            self.vel[0] - self.ang_vel * r[1],
            self.vel[1] + self.ang_vel * r[0],
        ]
    }

    /// Recomputes mass and rotational inertia for `BodyType::Dynamic` from `density`.
    pub fn recompute_mass_for_density(&mut self, density: f32) -> bool {
        if self.body_type != BodyType::Dynamic || !density.is_finite() || density <= 0.0 {
            return false;
        }
        let mass = self.shape.area() * density;
        let inertia = self.shape.unit_inertia() * density;
        if !mass.is_finite() || mass <= 0.0 || !inertia.is_finite() || inertia <= 0.0 {
            return false;
        }
        self.mass = mass;
        self.inv_mass = 1.0 / mass;
        self.inertia = inertia;
        self.inv_inertia = 1.0 / inertia;
        self.material.density = density;
        true
    }

    /// Advances pose by `(vel * dt, ang_vel * dt)`, rotating about the center of mass.
    /// Fast-paths symmetric shapes (`local_centroid == [0.0, 0.0]`) for bit-exact determinism.
    pub fn integrate_pose(&mut self, dt: f32) {
        self.apply_position_correction([self.vel[0] * dt, self.vel[1] * dt], self.ang_vel * dt);
    }

    /// Applies linear and angular position deltas about the body's center of mass.
    /// Fast-paths symmetric shapes (`local_centroid == [0.0, 0.0]`) for bit-exact determinism.
    pub fn apply_position_correction(&mut self, d_pos: [f32; 2], d_rot: f32) {
        if self.local_centroid == [0.0, 0.0] {
            self.pos[0] += d_pos[0];
            self.pos[1] += d_pos[1];
            self.rot += d_rot;
            return;
        }
        let com = add(self.world_center_of_mass(), d_pos);
        self.rot += d_rot;
        let (sin, cos) = sin_cos_rad(self.rot);
        let offset = rotate(self.local_centroid, cos, sin);
        self.pos = sub(com, offset);
    }
}
