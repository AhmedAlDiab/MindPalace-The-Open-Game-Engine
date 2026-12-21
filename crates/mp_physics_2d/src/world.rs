//! Fixed-capacity deterministic 2D physics world (`0` heap allocs during `step`).

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::joint::{JointId, PinJoint2D, solve_pin_joint};
use crate::narrowphase::{Contact2D, collide_bodies};
use crate::solver::{solve_contact_position, solve_contact_velocity, sort_contacts};
use crate::well::{GravityWell2D, WellId, apply_gravity_well};

pub const MAX_BODIES: usize = 256;
pub const MAX_JOINTS: usize = 128;
pub const MAX_WELLS: usize = 32;
pub const MAX_CONTACTS: usize = 512;

/// Simulation configuration for [`PhysicsWorld2D`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsConfig {
    pub gravity: [f32; 2],
    pub velocity_iterations: u8,
    pub position_iterations: u8,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.81],
            velocity_iterations: 8,
            position_iterations: 3,
        }
    }
}

/// Pre-allocated fixed-capacity physics world. Performs zero heap allocations
/// during `step`, contact detection, impulse solving, joints, and gravity wells.
pub struct PhysicsWorld2D {
    pub config: PhysicsConfig,
    bodies: Box<[Option<RigidBody2D>; MAX_BODIES]>,
    joints: Box<[Option<PinJoint2D>; MAX_JOINTS]>,
    wells: Box<[Option<GravityWell2D>; MAX_WELLS]>,
    contacts: Box<[Contact2D; MAX_CONTACTS]>,
    contact_count: usize,
    next_body_id: u32,
    next_joint_id: u32,
    next_well_id: u32,
}

impl PhysicsWorld2D {
    pub fn new(config: PhysicsConfig) -> Self {
        Self {
            config,
            bodies: Box::new([None; MAX_BODIES]),
            joints: Box::new([None; MAX_JOINTS]),
            wells: Box::new([None; MAX_WELLS]),
            contacts: Box::new([Contact2D::default(); MAX_CONTACTS]),
            contact_count: 0,
            next_body_id: 1,
            next_joint_id: 1,
            next_well_id: 1,
        }
    }

    pub fn add_body(&mut self, mut body: RigidBody2D) -> Option<BodyId> {
        let slot = self.bodies.iter_mut().find(|s| s.is_none())?;
        let id = BodyId(self.next_body_id);
        self.next_body_id = self.next_body_id.wrapping_add(1).max(1);
        body.id = id;
        *slot = Some(body);
        Some(id)
    }

    pub fn remove_body(&mut self, id: BodyId) -> bool {
        if let Some(slot) = self
            .bodies
            .iter_mut()
            .find(|s| s.is_some_and(|b| b.id == id))
        {
            *slot = None;
            for j in self.joints.iter_mut() {
                if j.is_some_and(|jn| jn.body_a == id || jn.body_b == id) {
                    *j = None;
                }
            }
            true
        } else {
            false
        }
    }

    pub fn body(&self, id: BodyId) -> Option<&RigidBody2D> {
        self.bodies
            .iter()
            .find_map(|s| s.as_ref().filter(|b| b.id == id))
    }

    pub fn body_mut(&mut self, id: BodyId) -> Option<&mut RigidBody2D> {
        self.bodies
            .iter_mut()
            .find_map(|s| s.as_mut().filter(|b| b.id == id))
    }

    pub fn add_pin_joint(&mut self, mut joint: PinJoint2D) -> Option<JointId> {
        let slot = self.joints.iter_mut().find(|s| s.is_none())?;
        let id = JointId(self.next_joint_id);
        self.next_joint_id = self.next_joint_id.wrapping_add(1).max(1);
        joint.id = id;
        *slot = Some(joint);
        Some(id)
    }

    pub fn remove_pin_joint(&mut self, id: JointId) -> bool {
        if let Some(slot) = self
            .joints
            .iter_mut()
            .find(|s| s.is_some_and(|j| j.id == id))
        {
            *slot = None;
            true
        } else {
            false
        }
    }

    pub fn add_gravity_well(&mut self, mut well: GravityWell2D) -> Option<WellId> {
        let slot = self.wells.iter_mut().find(|s| s.is_none())?;
        let id = WellId(self.next_well_id);
        self.next_well_id = self.next_well_id.wrapping_add(1).max(1);
        well.id = id;
        *slot = Some(well);
        Some(id)
    }

    pub fn remove_gravity_well(&mut self, id: WellId) -> bool {
        if let Some(slot) = self
            .wells
            .iter_mut()
            .find(|s| s.is_some_and(|w| w.id == id))
        {
            *slot = None;
            true
        } else {
            false
        }
    }

    pub fn contacts(&self) -> &[Contact2D] {
        &self.contacts[..self.contact_count]
    }

    /// Advances the simulation by `dt` seconds. Rejects non-finite or `<= 0` `dt`.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let gx = if self.config.gravity[0].is_finite() {
            self.config.gravity[0]
        } else {
            0.0
        };
        let gy = if self.config.gravity[1].is_finite() {
            self.config.gravity[1]
        } else {
            0.0
        };

        // 1. Apply gravity + wells and integrate velocities.
        for slot in self.bodies.iter_mut() {
            if let Some(body) = slot.as_mut()
                && body.body_type == BodyType::Dynamic
            {
                for well in self.wells.iter().flatten() {
                    apply_gravity_well(well, body);
                }
                body.vel[0] += (body.force[0] * body.inv_mass + gx * body.gravity_scale) * dt;
                body.vel[1] += (body.force[1] * body.inv_mass + gy * body.gravity_scale) * dt;
                body.ang_vel += body.torque * body.inv_inertia * dt;
                let ld = (1.0 - body.linear_damping * dt).clamp(0.0, 1.0);
                let ad = (1.0 - body.angular_damping * dt).clamp(0.0, 1.0);
                body.vel[0] *= ld;
                body.vel[1] *= ld;
                body.ang_vel *= ad;
            }
        }

        // 2. Narrowphase contact detection into fixed pre-allocated buffer.
        self.contact_count = 0;
        for i in 0..MAX_BODIES {
            let Some(a) = self.bodies[i] else { continue };
            for j in (i + 1)..MAX_BODIES {
                let Some(b) = self.bodies[j] else { continue };
                if let Some(m) = collide_bodies(&a, &b) {
                    let rem = MAX_CONTACTS - self.contact_count;
                    if rem == 0 {
                        break;
                    }
                    self.contact_count += m.push_into(&mut self.contacts[self.contact_count..]);
                }
            }
        }
        sort_contacts(&mut self.contacts[..self.contact_count]);

        // 3. Sequential impulse velocity iterations (contacts + pin joints).
        let vel_iters = self.config.velocity_iterations.max(1);
        for _ in 0..vel_iters {
            for ci in 0..self.contact_count {
                let c = self.contacts[ci];
                if let (Some(ia), Some(ib)) = (self.index_of(c.a), self.index_of(c.b))
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_contact_velocity(ba, bb, &c);
                    }
                }
            }
            for ji in 0..MAX_JOINTS {
                if let Some(joint) = self.joints[ji]
                    && let (Some(ia), Some(ib)) =
                        (self.index_of(joint.body_a), self.index_of(joint.body_b))
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_pin_joint(ba, bb, &joint, dt);
                    }
                }
            }
        }

        // 4. Integrate positions.
        for body in self.bodies.iter_mut().flatten() {
            if body.body_type != BodyType::Static {
                body.pos[0] += body.vel[0] * dt;
                body.pos[1] += body.vel[1] * dt;
                body.rot += body.ang_vel * dt;
            }
            body.clear_forces();
        }

        // 5. Positional correction iterations.
        let pos_iters = self.config.position_iterations;
        for _ in 0..pos_iters {
            for ci in 0..self.contact_count {
                let c = self.contacts[ci];
                if let (Some(ia), Some(ib)) = (self.index_of(c.a), self.index_of(c.b))
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_contact_position(ba, bb, &c);
                    }
                }
            }
        }
    }

    /// Deterministic FNV-1a state hash over active body kinematics in slot order.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for body in self.bodies.iter().flatten() {
            mix(&mut h, &body.id.0.to_le_bytes());
            for v in [
                body.pos[0],
                body.pos[1],
                body.rot,
                body.vel[0],
                body.vel[1],
                body.ang_vel,
            ] {
                mix(&mut h, &v.to_bits().to_le_bytes());
            }
        }
        h
    }

    fn index_of(&self, id: BodyId) -> Option<usize> {
        self.bodies
            .iter()
            .position(|s| s.is_some_and(|b| b.id == id))
    }
}

fn pair_mut<T>(slice: &mut [T], i: usize, j: usize) -> (&mut T, &mut T) {
    assert_ne!(i, j);
    if i < j {
        let (left, right) = slice.split_at_mut(j);
        (&mut left[i], &mut right[0])
    } else {
        let (left, right) = slice.split_at_mut(i);
        (&mut right[0], &mut left[j])
    }
}
