//! Canonical FNV-1a state hashing for [`PhysicsWorld2D`](crate::PhysicsWorld2D).

use crate::body::RigidBody2D;
use crate::world::MAX_BODIES;

/// Hashes all active bodies in canonical ascending [`BodyId`](crate::BodyId) order.
pub(crate) fn hash_bodies(bodies: &[Option<RigidBody2D>; MAX_BODIES]) -> u64 {
    let mut order = [(0u32, 0usize); MAX_BODIES];
    let mut count = 0usize;
    for (slot, body) in bodies.iter().enumerate() {
        if let Some(b) = body {
            order[count] = (b.id.0, slot);
            count += 1;
        }
    }
    order[..count].sort_unstable_by_key(|&(id, _)| id);

    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for &(_, slot) in &order[..count] {
        let Some(b) = bodies[slot].as_ref() else {
            continue;
        };
        mix(&mut h, &b.id.0.to_le_bytes());
        for v in [b.pos[0], b.pos[1], b.rot, b.vel[0], b.vel[1], b.ang_vel] {
            let canon = if v == 0.0 { 0.0_f32 } else { v };
            mix(&mut h, &canon.to_bits().to_le_bytes());
        }
    }
    h
}
