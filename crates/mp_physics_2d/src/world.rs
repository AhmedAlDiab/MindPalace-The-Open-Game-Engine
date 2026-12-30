//! Fixed-capacity deterministic 2D physics world (`0` heap allocs during `step`).

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::ccd_sleep;
use crate::joint::{JointId, PinJoint2D, solve_pin_joint, warm_start_pin_joint};
use crate::joint_extra::{
    DistanceJoint2D, JointBreakEvent, WeldJoint2D, solve_distance_joint, solve_weld_joint,
    warm_start_distance_joint, warm_start_weld_joint,
};
use crate::material::{MaterialId, MaterialTable, SharedMaterial};
use crate::narrowphase::{Contact2D, collide_bodies};
use crate::sensor::{SensorTracker, TriggerEvent};
use crate::solver::{
    solve_contact_position, solve_contact_velocity_with_materials, sort_contacts,
    warm_start_contact,
};
use crate::warm_start::{BodyIndex, ContactCache, SweepScratch};
use crate::well::{GravityWell2D, WellId, apply_gravity_well};

/// Maximum bodies constant.
pub const MAX_BODIES: usize = 512;
/// Maximum joints constant.
pub const MAX_JOINTS: usize = 128;
/// Maximum wells constant.
pub const MAX_WELLS: usize = 32;
/// Maximum contacts constant.
pub const MAX_CONTACTS: usize = 1024;
/// Maximum velocity iterations constant.
pub const MAX_VELOCITY_ITERATIONS: u8 = 32;
/// Maximum position iterations constant.
pub const MAX_POSITION_ITERATIONS: u8 = 16;

/// Simulation configuration for [`PhysicsWorld2D`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsConfig {
    /// Gravity.
    pub gravity: [f32; 2],
    /// Velocity iterations.
    pub velocity_iterations: u8,
    /// Position iterations.
    pub position_iterations: u8,
    /// When `true` (default), overflowing `MAX_CONTACTS` triggers a `debug_assert!`.
    pub debug_assert_on_overflow: bool,
    /// When `true`, dynamic bodies below velocity thresholds sleep deterministically (`false` by default).
    pub sleep_enabled: bool,
    /// Linear speed ceiling (units/s) below which a dynamic body counts toward sleeping.
    pub sleep_linear_threshold: f32,
    /// Angular speed ceiling (rad/s) below which a dynamic body counts toward sleeping.
    pub sleep_angular_threshold: f32,
    /// Consecutive calm ticks required before entering sleep.
    pub sleep_ticks_threshold: u16,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.81],
            velocity_iterations: 8,
            position_iterations: 3,
            debug_assert_on_overflow: true,
            sleep_enabled: false,
            sleep_linear_threshold: 2.0,
            sleep_angular_threshold: 0.05,
            sleep_ticks_threshold: 30,
        }
    }
}

/// Pre-allocated fixed-capacity physics world. Performs zero heap allocations
/// during `step`, contact detection, impulse solving, joints, and gravity wells.
pub struct PhysicsWorld2D {
    /// Config.
    pub config: PhysicsConfig,
    bodies: Box<[Option<RigidBody2D>; MAX_BODIES]>,
    joints: Box<[Option<PinJoint2D>; MAX_JOINTS]>,
    distance_joints: Box<[Option<DistanceJoint2D>; MAX_JOINTS]>,
    weld_joints: Box<[Option<WeldJoint2D>; MAX_JOINTS]>,
    joint_breaks: Box<[JointBreakEvent; MAX_JOINTS]>,
    joint_break_count: usize,
    wells: Box<[Option<GravityWell2D>; MAX_WELLS]>,
    materials: MaterialTable,
    contacts: Box<[Contact2D; MAX_CONTACTS]>,
    contact_cache: ContactCache,
    body_index: Box<BodyIndex>,
    sweep: Box<SweepScratch>,
    sensors: SensorTracker,
    contact_count: usize,
    dropped_contacts: u32,
    next_body_id: Option<u32>,
    next_joint_id: Option<u32>,
    next_well_id: Option<u32>,
}

impl core::fmt::Debug for PhysicsWorld2D {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let bodies = self.bodies.iter().filter(|b| b.is_some()).count();
        let joints = self.joints.iter().filter(|j| j.is_some()).count();
        let wells = self.wells.iter().filter(|w| w.is_some()).count();
        f.debug_struct("PhysicsWorld2D")
            .field("config", &self.config)
            .field("bodies", &bodies)
            .field("joints", &joints)
            .field("wells", &wells)
            .field("contact_count", &self.contact_count)
            .field("dropped_contacts", &self.dropped_contacts)
            .finish()
    }
}

impl PhysicsWorld2D {
    /// Create a new instance.
    pub fn new(config: PhysicsConfig) -> Self {
        Self {
            config,
            bodies: Box::new([None; MAX_BODIES]),
            joints: Box::new([None; MAX_JOINTS]),
            distance_joints: Box::new([None; MAX_JOINTS]),
            weld_joints: Box::new([None; MAX_JOINTS]),
            joint_breaks: Box::new([JointBreakEvent::default(); MAX_JOINTS]),
            joint_break_count: 0,
            wells: Box::new([None; MAX_WELLS]),
            materials: MaterialTable::new(),
            contacts: Box::new([Contact2D::default(); MAX_CONTACTS]),
            contact_cache: ContactCache::new(),
            body_index: Box::new(BodyIndex::new()),
            sweep: Box::new([(0usize, [0.0_f32; 2], [0.0_f32; 2]); MAX_BODIES]),
            sensors: SensorTracker::new(),
            contact_count: 0,
            dropped_contacts: 0,
            next_body_id: Some(1),
            next_joint_id: Some(1),
            next_well_id: Some(1),
        }
    }

    /// Add material.
    pub fn add_material(&mut self, material: SharedMaterial) -> Option<MaterialId> {
        self.materials.add(material)
    }

    /// Set material.
    pub fn set_material(&mut self, id: MaterialId, material: SharedMaterial) -> bool {
        if !self.materials.set(id, material) {
            return false;
        }
        if let Some(updated) = self.materials.get(id) {
            for body in self.bodies.iter_mut().flatten() {
                if body.material_id == Some(id) {
                    body.recompute_mass_for_density(updated.material.density);
                }
            }
        }
        true
    }

    /// Material.
    pub fn material(&self, id: MaterialId) -> Option<SharedMaterial> {
        self.materials.get(id)
    }

    /// Remove material.
    pub fn remove_material(&mut self, id: MaterialId) -> bool {
        self.materials.remove(id)
    }

    /// Add body.
    pub fn add_body(&mut self, mut body: RigidBody2D) -> Option<BodyId> {
        let raw = self.next_body_id?;
        let slot = self.bodies.iter_mut().find(|s| s.is_none())?;
        if let Some(mat_id) = body.material_id
            && let Some(shared) = self.materials.get(mat_id)
        {
            body.recompute_mass_for_density(shared.material.density);
        }
        self.next_body_id = raw.checked_add(1);
        body.id = BodyId(raw);
        *slot = Some(body);
        Some(BodyId(raw))
    }

    /// Remove body.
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
            for j in self.distance_joints.iter_mut() {
                if j.is_some_and(|jn| jn.body_a == id || jn.body_b == id) {
                    *j = None;
                }
            }
            for j in self.weld_joints.iter_mut() {
                if j.is_some_and(|jn| jn.body_a == id || jn.body_b == id) {
                    *j = None;
                }
            }
            true
        } else {
            false
        }
    }

    /// Body.
    pub fn body(&self, id: BodyId) -> Option<&RigidBody2D> {
        self.bodies
            .iter()
            .find_map(|s| s.as_ref().filter(|b| b.id == id))
    }

    /// Body mut.
    pub fn body_mut(&mut self, id: BodyId) -> Option<&mut RigidBody2D> {
        self.bodies
            .iter_mut()
            .find_map(|s| s.as_mut().filter(|b| b.id == id))
    }

    /// Add pin joint.
    pub fn add_pin_joint(&mut self, mut joint: PinJoint2D) -> Option<JointId> {
        if joint.body_a == joint.body_b
            || self.body(joint.body_a).is_none()
            || self.body(joint.body_b).is_none()
        {
            return None;
        }
        let raw = self.next_joint_id?;
        let slot = self.joints.iter_mut().find(|s| s.is_none())?;
        self.next_joint_id = raw.checked_add(1);
        joint.id = JointId(raw);
        *slot = Some(joint);
        Some(JointId(raw))
    }

    /// Pin joint.
    pub fn pin_joint(&self, id: JointId) -> Option<&PinJoint2D> {
        self.joints
            .iter()
            .find_map(|s| s.as_ref().filter(|j| j.id == id))
    }

    /// Remove pin joint.
    pub fn remove_pin_joint(&mut self, id: JointId) -> bool {
        let Some(slot) = self
            .joints
            .iter_mut()
            .find(|s| s.is_some_and(|j| j.id == id))
        else {
            return false;
        };
        *slot = None;
        true
    }

    /// Add distance joint.
    pub fn add_distance_joint(&mut self, mut joint: DistanceJoint2D) -> Option<JointId> {
        if joint.body_a == joint.body_b
            || self.body(joint.body_a).is_none()
            || self.body(joint.body_b).is_none()
        {
            return None;
        }
        let raw = self.next_joint_id?;
        let slot = self.distance_joints.iter_mut().find(|s| s.is_none())?;
        self.next_joint_id = raw.checked_add(1);
        joint.id = JointId(raw);
        *slot = Some(joint);
        Some(JointId(raw))
    }

    /// Distance joint.
    pub fn distance_joint(&self, id: JointId) -> Option<&DistanceJoint2D> {
        self.distance_joints
            .iter()
            .find_map(|s| s.as_ref().filter(|j| j.id == id))
    }

    /// Remove distance joint.
    pub fn remove_distance_joint(&mut self, id: JointId) -> bool {
        let Some(slot) = self
            .distance_joints
            .iter_mut()
            .find(|s| s.is_some_and(|j| j.id == id))
        else {
            return false;
        };
        *slot = None;
        true
    }

    /// Add weld joint.
    pub fn add_weld_joint(&mut self, mut joint: WeldJoint2D) -> Option<JointId> {
        if joint.body_a == joint.body_b
            || self.body(joint.body_a).is_none()
            || self.body(joint.body_b).is_none()
        {
            return None;
        }
        let raw = self.next_joint_id?;
        let slot = self.weld_joints.iter_mut().find(|s| s.is_none())?;
        self.next_joint_id = raw.checked_add(1);
        joint.id = JointId(raw);
        *slot = Some(joint);
        Some(JointId(raw))
    }

    /// Weld joint.
    pub fn weld_joint(&self, id: JointId) -> Option<&WeldJoint2D> {
        self.weld_joints
            .iter()
            .find_map(|s| s.as_ref().filter(|j| j.id == id))
    }

    /// Remove weld joint.
    pub fn remove_weld_joint(&mut self, id: JointId) -> bool {
        let Some(slot) = self
            .weld_joints
            .iter_mut()
            .find(|s| s.is_some_and(|j| j.id == id))
        else {
            return false;
        };
        *slot = None;
        true
    }

    /// Deterministic joint break events emitted during the most recent `step`.
    pub fn joint_break_events(&self) -> &[JointBreakEvent] {
        &self.joint_breaks[..self.joint_break_count]
    }

    /// Add gravity well.
    pub fn add_gravity_well(&mut self, mut well: GravityWell2D) -> Option<WellId> {
        let raw = self.next_well_id?;
        let slot = self.wells.iter_mut().find(|s| s.is_none())?;
        self.next_well_id = raw.checked_add(1);
        well.id = WellId(raw);
        *slot = Some(well);
        Some(WellId(raw))
    }

    /// Remove gravity well.
    pub fn remove_gravity_well(&mut self, id: WellId) -> bool {
        let Some(slot) = self
            .wells
            .iter_mut()
            .find(|s| s.is_some_and(|w| w.id == id))
        else {
            return false;
        };
        *slot = None;
        true
    }

    /// Contacts.
    pub fn contacts(&self) -> &[Contact2D] {
        &self.contacts[..self.contact_count]
    }

    /// Deterministic sensor/trigger events emitted during the most recent `step`.
    pub fn trigger_events(&self) -> &[TriggerEvent] {
        self.sensors.events()
    }

    pub(crate) fn bodies_slice(&self) -> &[Option<RigidBody2D>; MAX_BODIES] {
        &self.bodies
    }

    /// Contacts dropped during the last `step` because `MAX_CONTACTS` was full.
    /// Manifolds are never split in half.
    pub fn dropped_contacts(&self) -> u32 {
        self.dropped_contacts
    }

    fn resolve_material(&self, body: &RigidBody2D) -> SharedMaterial {
        body.material_id
            .and_then(|id| self.materials.get(id))
            .unwrap_or_else(|| SharedMaterial::from(body.material))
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
        for body in self.bodies.iter_mut().flatten() {
            if body.body_type == BodyType::Dynamic && !body.sleeping {
                for well in self.wells.iter().flatten() {
                    apply_gravity_well(well, body);
                }
                let (bgx, bgy) = match body.gravity_override {
                    Some([ox, oy]) if ox.is_finite() && oy.is_finite() => (ox, oy),
                    _ => (gx, gy),
                };
                let gscale = if body.gravity_scale.is_finite() {
                    body.gravity_scale
                } else {
                    0.0
                };
                body.vel[0] += (body.force[0] * body.inv_mass + bgx * gscale) * dt;
                body.vel[1] += (body.force[1] * body.inv_mass + bgy * gscale) * dt;
                body.ang_vel += body.torque * body.inv_inertia * dt;
                let ld = (1.0 - body.linear_damping * dt).clamp(0.0, 1.0);
                let ad = (1.0 - body.angular_damping * dt).clamp(0.0, 1.0);
                body.vel[0] *= ld;
                body.vel[1] *= ld;
                body.ang_vel *= ad;
            }
        }

        // 2. Zero-alloc 1D sort-and-sweep broadphase + narrowphase contact detection.
        self.contact_count = 0;
        self.dropped_contacts = 0;
        self.joint_break_count = 0;
        self.sensors.begin_step();
        let mut live = 0usize;
        for i in 0..MAX_BODIES {
            let Some(body) = self.bodies[i] else { continue };
            let aabb = body.shape.aabb(body.pos, body.rot);
            let mut k = live;
            while k > 0 && self.sweep[k - 1].1[0] > aabb.min[0] {
                self.sweep[k] = self.sweep[k - 1];
                k -= 1;
            }
            self.sweep[k] = (i, aabb.min, aabb.max);
            live += 1;
        }
        for s_i in 0..live {
            let (i, a_min, a_max) = self.sweep[s_i];
            let Some(a) = self.bodies[i] else { continue };
            for &(j, b_min, b_max) in &self.sweep[(s_i + 1)..live] {
                if b_min[0] > a_max[0] {
                    break;
                }
                if b_max[1] < a_min[1] || b_min[1] > a_max[1] {
                    continue;
                }
                let Some(b) = self.bodies[j] else { continue };
                let (first, second) = if a.id <= b.id { (a, b) } else { (b, a) };
                if let Some(m) = collide_bodies(&first, &second) {
                    if first.is_sensor || second.is_sensor {
                        if first.is_sensor {
                            self.sensors.record_pair(first.id, second.id);
                        }
                        if second.is_sensor {
                            self.sensors.record_pair(second.id, first.id);
                        }
                        continue;
                    }
                    let needed = (m.count as usize).min(2);
                    if self.contact_count + needed <= MAX_CONTACTS {
                        self.contact_count += m.push_into(&mut self.contacts[self.contact_count..]);
                    } else {
                        self.dropped_contacts = self.dropped_contacts.saturating_add(needed as u32);
                    }
                }
            }
        }
        self.sensors.finalize_step();
        if self.config.debug_assert_on_overflow {
            debug_assert!(
                self.dropped_contacts == 0,
                "mp_physics_2d contact buffer overflow: dropped {} contacts (MAX_CONTACTS={MAX_CONTACTS})",
                self.dropped_contacts
            );
        }
        sort_contacts(&mut self.contacts[..self.contact_count]);
        self.contact_cache
            .warm_start(&mut self.contacts[..self.contact_count]);
        self.body_index.rebuild(&self.bodies);
        if self.config.sleep_enabled {
            ccd_sleep::wake_contact_partners(
                &mut self.bodies,
                &self.contacts[..self.contact_count],
                &self.body_index,
            );
        }

        // 3. Warm-start contacts and pin joints before sequential velocity iterations.
        for ci in 0..self.contact_count {
            let c = &self.contacts[ci];
            if let (Some(ia), Some(ib)) = (self.body_index.get(c.a.0), self.body_index.get(c.b.0))
                && ia != ib
            {
                let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                    warm_start_contact(ba, bb, c);
                }
            }
        }
        for ji in 0..MAX_JOINTS {
            if let Some(joint) = self.joints[ji].as_mut()
                && let (Some(ia), Some(ib)) = (
                    self.body_index.get(joint.body_a.0),
                    self.body_index.get(joint.body_b.0),
                )
                && ia != ib
            {
                let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                    warm_start_pin_joint(ba, bb, joint);
                }
            }
        }
        for ji in 0..MAX_JOINTS {
            if let Some(joint) = self.distance_joints[ji].as_mut()
                && let (Some(ia), Some(ib)) = (
                    self.body_index.get(joint.body_a.0),
                    self.body_index.get(joint.body_b.0),
                )
                && ia != ib
            {
                let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                    warm_start_distance_joint(ba, bb, joint);
                }
            }
        }
        for ji in 0..MAX_JOINTS {
            if let Some(joint) = self.weld_joints[ji].as_mut()
                && let (Some(ia), Some(ib)) = (
                    self.body_index.get(joint.body_a.0),
                    self.body_index.get(joint.body_b.0),
                )
                && ia != ib
            {
                let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                    warm_start_weld_joint(ba, bb, joint);
                }
            }
        }

        // 4. Sequential impulse velocity iterations (contacts + pin joints).
        let vel_iters = self
            .config
            .velocity_iterations
            .clamp(1, MAX_VELOCITY_ITERATIONS);
        for _ in 0..vel_iters {
            for ci in 0..self.contact_count {
                let (a_id, b_id) = (self.contacts[ci].a, self.contacts[ci].b);
                if let (Some(ia), Some(ib)) =
                    (self.body_index.get(a_id.0), self.body_index.get(b_id.0))
                    && ia != ib
                {
                    let (mat_a, mat_b) = match (self.bodies[ia].as_ref(), self.bodies[ib].as_ref())
                    {
                        (Some(ba), Some(bb)) => {
                            (self.resolve_material(ba), self.resolve_material(bb))
                        }
                        _ => continue,
                    };
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_contact_velocity_with_materials(
                            ba,
                            bb,
                            &mut self.contacts[ci],
                            mat_a,
                            mat_b,
                        );
                    }
                }
            }
            for ji in 0..MAX_JOINTS {
                if let Some(joint) = self.joints[ji].as_mut()
                    && let (Some(ia), Some(ib)) = (
                        self.body_index.get(joint.body_a.0),
                        self.body_index.get(joint.body_b.0),
                    )
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_pin_joint(ba, bb, joint, dt);
                    }
                }
            }
            for ji in 0..MAX_JOINTS {
                let mut broke = None;
                if let Some(joint) = self.distance_joints[ji].as_mut()
                    && let (Some(ia), Some(ib)) = (
                        self.body_index.get(joint.body_a.0),
                        self.body_index.get(joint.body_b.0),
                    )
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut())
                        && let Some(tension) = solve_distance_joint(ba, bb, joint, dt)
                    {
                        broke = Some(JointBreakEvent {
                            joint_id: joint.id,
                            body_a: joint.body_a,
                            body_b: joint.body_b,
                            tension,
                        });
                    }
                }
                if let Some(ev) = broke {
                    self.distance_joints[ji] = None;
                    if self.joint_break_count < MAX_JOINTS {
                        self.joint_breaks[self.joint_break_count] = ev;
                        self.joint_break_count += 1;
                    }
                }
            }
            for ji in 0..MAX_JOINTS {
                if let Some(joint) = self.weld_joints[ji].as_mut()
                    && let (Some(ia), Some(ib)) = (
                        self.body_index.get(joint.body_a.0),
                        self.body_index.get(joint.body_b.0),
                    )
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_weld_joint(ba, bb, joint, dt);
                    }
                }
            }
        }
        self.contact_cache
            .store(&self.contacts[..self.contact_count]);

        // 5. Integrate positions (swept CCD for opt-in `ccd` bodies).
        ccd_sleep::integrate_with_ccd(&mut self.bodies, dt);

        // 6. Positional correction iterations.
        let pos_iters = self
            .config
            .position_iterations
            .clamp(1, MAX_POSITION_ITERATIONS);
        for _ in 0..pos_iters {
            for ci in 0..self.contact_count {
                let c = self.contacts[ci];
                if let (Some(ia), Some(ib)) =
                    (self.body_index.get(c.a.0), self.body_index.get(c.b.0))
                    && ia != ib
                {
                    let (a, b) = pair_mut(&mut *self.bodies, ia, ib);
                    if let (Some(ba), Some(bb)) = (a.as_mut(), b.as_mut()) {
                        solve_contact_position(ba, bb, &c);
                    }
                }
            }
        }

        // 7. Opt-in deterministic body sleeping.
        ccd_sleep::update_sleeping(&mut self.bodies, &self.config);
    }

    /// Deterministic FNV-1a state hash over active body kinematics in canonical `BodyId` order.
    pub fn state_hash(&self) -> u64 {
        crate::world_hash::hash_bodies(&self.bodies)
    }

    #[cfg(test)]
    fn set_next_ids_for_test(&mut self, id: u32) {
        self.next_body_id = Some(id);
        self.next_joint_id = Some(id);
        self.next_well_id = Some(id);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material2D;
    use crate::shape::ColliderShape;
    use crate::well::Falloff;

    #[test]
    fn id_counters_exhaust_without_wrapping_to_live_ids() {
        let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
        let circle = ColliderShape::Circle { radius: 0.5 };
        let body =
            RigidBody2D::new_dynamic(BodyId(0), circle, Material2D::default(), [0.0, 0.0], 0.0)
                .unwrap();
        let first = world.add_body(body).unwrap();
        world.set_next_ids_for_test(u32::MAX);
        assert_eq!(world.add_body(body), Some(BodyId(u32::MAX)));
        assert_eq!(world.add_body(body), None);
        assert!(world.body(first).is_some());

        let j = PinJoint2D::new(JointId(0), first, BodyId(u32::MAX), [0.0, 0.0], [0.0, 0.0]);
        assert_eq!(world.add_pin_joint(j), Some(JointId(u32::MAX)));
        assert_eq!(world.add_pin_joint(j), None);

        let w = GravityWell2D::new(WellId(0), [0.0, 0.0], 1.0, 0.1, 0.0, Falloff::Linear);
        assert_eq!(world.add_gravity_well(w), Some(WellId(u32::MAX)));
        assert_eq!(world.add_gravity_well(w), None);
    }

    #[test]
    fn add_pin_joint_rejects_missing_or_identical_endpoints() {
        let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
        let shape = ColliderShape::Circle { radius: 0.5 };
        let body =
            RigidBody2D::new_dynamic(BodyId(0), shape, Material2D::default(), [0.0, 0.0], 0.0)
                .unwrap();
        let a = world.add_body(body).unwrap();
        let self_joint = PinJoint2D::new(JointId(0), a, a, [0.0, 0.0], [0.0, 0.0]);
        assert_eq!(world.add_pin_joint(self_joint), None);
        let missing_joint = PinJoint2D::new(JointId(0), a, BodyId(999), [0.0, 0.0], [0.0, 0.0]);
        assert_eq!(world.add_pin_joint(missing_joint), None);
    }

    #[test]
    fn per_body_gravity_scale_and_override_apply_independently() {
        let mut world = PhysicsWorld2D::new(PhysicsConfig {
            gravity: [0.0, -10.0],
            ..PhysicsConfig::default()
        });
        let shape = ColliderShape::Circle { radius: 0.5 };
        let b_default =
            RigidBody2D::new_dynamic(BodyId(0), shape, Material2D::default(), [0.0, 0.0], 0.0)
                .unwrap();
        let b_half = b_default.with_gravity_scale(0.5);
        let b_override = b_default.with_gravity_override([4.0, 2.0]);
        let id_def = world.add_body(b_default).unwrap();
        let id_half = world.add_body(b_half).unwrap();
        let id_ovr = world.add_body(b_override).unwrap();

        world.step(1.0);
        assert!((world.body(id_def).unwrap().vel[1] - -10.0).abs() < 1e-4);
        assert!((world.body(id_half).unwrap().vel[1] - -5.0).abs() < 1e-4);
        assert!((world.body(id_ovr).unwrap().vel[0] - 4.0).abs() < 1e-4);
        assert!((world.body(id_ovr).unwrap().vel[1] - 2.0).abs() < 1e-4);
    }
}
