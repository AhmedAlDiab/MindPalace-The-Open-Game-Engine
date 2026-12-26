//! Fixed-capacity spatial lookup, broadphase scratch, and warm-start contact cache.

use crate::body::RigidBody2D;
use crate::narrowphase::Contact2D;
use crate::shape::{dot, sub};
use crate::world::{MAX_BODIES, MAX_CONTACTS};

/// Power-of-two capacity for the open-addressed [`BodyIndex`] table.
pub(crate) const BODY_INDEX_CAPACITY: usize = MAX_BODIES * 2;

/// Maximum squared local-anchor drift allowed when matching a cached contact.
const WARM_START_ANCHOR_TOL_SQ: f32 = 1e-2;
/// Minimum normal alignment (`dot`) required to reuse cached impulses.
const WARM_START_NORMAL_DOT: f32 = 0.9;

/// Reusable broadphase 1D sort-and-sweep scratch buffer (`(slot, min, max)`).
pub(crate) type SweepScratch = [(usize, [f32; 2], [f32; 2]); MAX_BODIES];

/// Fixed-capacity open-addressed map from `BodyId.0` to body slot index.
pub(crate) struct BodyIndex {
    entries: [Option<(u32, u16)>; BODY_INDEX_CAPACITY],
}

impl BodyIndex {
    pub(crate) fn new() -> Self {
        Self {
            entries: [None; BODY_INDEX_CAPACITY],
        }
    }

    pub(crate) fn rebuild(&mut self, bodies: &[Option<RigidBody2D>; MAX_BODIES]) {
        self.entries.fill(None);
        for (slot, body) in bodies.iter().enumerate() {
            let Some(body) = body else { continue };
            let key = body.id.0;
            let mut i = Self::hash(key);
            while self.entries[i].is_some_and(|(k, _)| k != key) {
                i = (i + 1) & (BODY_INDEX_CAPACITY - 1);
            }
            self.entries[i] = Some((key, slot as u16));
        }
    }

    pub(crate) fn get(&self, id: u32) -> Option<usize> {
        let mut i = Self::hash(id);
        for _ in 0..BODY_INDEX_CAPACITY {
            match self.entries[i] {
                Some((key, slot)) if key == id => return Some(slot as usize),
                None => return None,
                Some(_) => i = (i + 1) & (BODY_INDEX_CAPACITY - 1),
            }
        }
        None
    }

    #[inline]
    fn hash(id: u32) -> usize {
        (id.wrapping_mul(0x9E37_79B1) as usize) & (BODY_INDEX_CAPACITY - 1)
    }
}

/// Fixed-capacity previous-step contact cache for deterministic warm starting.
pub(crate) struct ContactCache {
    contacts: Box<[Contact2D; MAX_CONTACTS]>,
    count: usize,
}

impl ContactCache {
    pub(crate) fn new() -> Self {
        Self {
            contacts: Box::new([Contact2D::default(); MAX_CONTACTS]),
            count: 0,
        }
    }

    /// Transfers cached impulses onto sorted `current` contacts in O(C) time.
    ///
    /// Both `self.contacts[..self.count]` and `current` are sorted by
    /// `(a.0, b.0)`. Within each matching pair, a previous contact is consumed
    /// at most once when both local anchors stay within tolerance and the
    /// normal remains aligned.
    pub(crate) fn warm_start(&self, current: &mut [Contact2D]) {
        let prev = &self.contacts[..self.count];
        let mut pi = 0usize;
        let mut ci = 0usize;
        while pi < prev.len() && ci < current.len() {
            let p_key = (prev[pi].a.0, prev[pi].b.0);
            let c_key = (current[ci].a.0, current[ci].b.0);
            if p_key < c_key {
                pi += 1;
                continue;
            }
            if c_key < p_key {
                ci += 1;
                continue;
            }
            // Advance past the full contiguous run for this body pair.
            let p_start = pi;
            while pi < prev.len() && (prev[pi].a.0, prev[pi].b.0) == p_key {
                pi += 1;
            }
            let c_start = ci;
            while ci < current.len() && (current[ci].a.0, current[ci].b.0) == c_key {
                ci += 1;
            }
            // Track consumed prev contacts for this pair without heap allocation.
            let p_run = pi - p_start;
            let mut used = [false; 8];
            for cur in &mut current[c_start..ci] {
                let mut best_idx = None;
                let mut best_dist = WARM_START_ANCHOR_TOL_SQ;
                for offset in 0..p_run.min(used.len()) {
                    if used[offset] {
                        continue;
                    }
                    let old = &prev[p_start + offset];
                    if dot(old.normal, cur.normal) <= WARM_START_NORMAL_DOT {
                        continue;
                    }
                    let da = sub(old.local_a, cur.local_a);
                    let db = sub(old.local_b, cur.local_b);
                    let dist_a = dot(da, da);
                    let dist_b = dot(db, db);
                    if dist_a <= WARM_START_ANCHOR_TOL_SQ && dist_b <= WARM_START_ANCHOR_TOL_SQ {
                        let score = dist_a.max(dist_b);
                        if score <= best_dist {
                            best_dist = score;
                            best_idx = Some(offset);
                        }
                    }
                }
                if let Some(offset) = best_idx {
                    used[offset] = true;
                    let old = &prev[p_start + offset];
                    if old.normal_impulse.is_finite() && old.tangent_impulse.is_finite() {
                        cur.normal_impulse = old.normal_impulse.max(0.0);
                        cur.tangent_impulse = old.tangent_impulse;
                    }
                }
            }
        }
    }

    /// Saves the current step's solved contacts for the next step.
    pub(crate) fn store(&mut self, current: &[Contact2D]) {
        let len = current.len().min(MAX_CONTACTS);
        self.contacts[..len].copy_from_slice(&current[..len]);
        self.count = len;
    }
}
