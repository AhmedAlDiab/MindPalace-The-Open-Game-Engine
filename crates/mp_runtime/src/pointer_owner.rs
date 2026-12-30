//! Fixed-capacity pointer ownership and unclaimed-move re-arm primitive.
//!
//! Tracks up to [`MAX_POINTER_SLOTS`] logical control slots (e.g. virtual
//! stick, action button, camera drag) without heap allocation so games can
//! route multi-touch input deterministically and recover cleanly across
//! in-game restarts or focus loss.

/// Number of independent logical pointer ownership slots.
pub const MAX_POINTER_SLOTS: usize = 8;

/// Zero-allocation table mapping logical control slots to active pointer ids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerOwnership {
    slots: [Option<u32>; MAX_POINTER_SLOTS],
}

impl PointerOwnership {
    /// Create an empty ownership table with all slots unclaimed.
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_POINTER_SLOTS],
        }
    }

    /// Claim `pointer_id` for logical `slot`.
    ///
    /// Returns `true` if `slot` now owns `pointer_id` (including when it
    /// already did). Returns `false` if `slot >= MAX_POINTER_SLOTS`, if `slot`
    /// is occupied by a different pointer, or if `pointer_id` is already owned
    /// by another slot.
    pub fn claim_pointer(&mut self, slot: u8, pointer_id: u32) -> bool {
        let Some(entry) = self.slots.get(slot as usize).copied() else {
            return false;
        };
        if entry == Some(pointer_id) {
            return true;
        }
        if entry.is_some() || self.owner_of(pointer_id).is_some() {
            return false;
        }
        self.slots[slot as usize] = Some(pointer_id);
        true
    }

    /// Return the pointer id currently owned by `slot`, if any.
    pub fn pointer_for(&self, slot: u8) -> Option<u32> {
        self.slots.get(slot as usize).copied().flatten()
    }

    /// Return the logical slot currently owning `pointer_id`, if any.
    pub fn owner_of(&self, pointer_id: u32) -> Option<u8> {
        self.slots
            .iter()
            .position(|entry| *entry == Some(pointer_id))
            .map(|idx| idx as u8)
    }

    /// Release whichever pointer is held by `slot`.
    pub fn release_pointer(&mut self, slot: u8) {
        if let Some(entry) = self.slots.get_mut(slot as usize) {
            *entry = None;
        }
    }

    /// Release `pointer_id` from whichever slot owns it.
    pub fn release_pointer_id(&mut self, pointer_id: u32) {
        for entry in &mut self.slots {
            if *entry == Some(pointer_id) {
                *entry = None;
            }
        }
    }

    /// Release every logical slot (e.g. on scene reload or restart).
    pub fn release_all_pointers(&mut self) {
        self.slots = [None; MAX_POINTER_SLOTS];
    }

    /// Re-arm an empty `slot` from an unclaimed `Move` sample once pointer
    /// travel from `anchor` exceeds `min_delta_px`.
    ///
    /// Returns `false` if any float is non-finite, `min_delta_px < 0.0`,
    /// `slot` is out of range or already occupied, `pointer_id` is owned by
    /// another slot, or the distance does not strictly exceed `min_delta_px`.
    pub fn try_rearm_unclaimed_move(
        &mut self,
        slot: u8,
        pointer_id: u32,
        anchor: [f32; 2],
        current: [f32; 2],
        min_delta_px: f32,
    ) -> bool {
        if !anchor[0].is_finite()
            || !anchor[1].is_finite()
            || !current[0].is_finite()
            || !current[1].is_finite()
            || !min_delta_px.is_finite()
            || min_delta_px < 0.0
        {
            return false;
        }
        if self.pointer_for(slot).is_some() || self.owner_of(pointer_id).is_some() {
            return false;
        }
        let dx = current[0] - anchor[0];
        let dy = current[1] - anchor[1];
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        if dx.hypot(dy) > min_delta_px {
            self.claim_pointer(slot, pointer_id)
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_owner_and_release_prevent_cross_slot_stealing() {
        let mut own = PointerOwnership::new();
        assert!(own.claim_pointer(0, 7));
        assert!(own.claim_pointer(0, 7)); // idempotent
        assert!(!own.claim_pointer(1, 7)); // already owned by slot 0
        assert!(!own.claim_pointer(0, 8)); // slot 0 occupied
        assert!(!own.claim_pointer(MAX_POINTER_SLOTS as u8, 9)); // out of range
        assert_eq!(own.pointer_for(0), Some(7));
        assert_eq!(own.owner_of(7), Some(0));
        assert_eq!(own.owner_of(8), None);

        own.release_pointer_id(7);
        assert_eq!(own.pointer_for(0), None);
        assert!(own.claim_pointer(1, 7));
        assert_eq!(own.owner_of(7), Some(1));

        own.release_pointer(1);
        assert_eq!(own.pointer_for(1), None);
    }

    #[test]
    fn held_pointer_across_restart_rearms_on_move_past_threshold() {
        let mut own = PointerOwnership::new();
        assert!(own.claim_pointer(0, 3));
        // Simulate in-game restart clearing all active ownership slots.
        own.release_all_pointers();
        assert_eq!(own.pointer_for(0), None);
        assert_eq!(own.owner_of(3), None);

        // Small jitter below threshold does not re-arm.
        assert!(!own.try_rearm_unclaimed_move(0, 3, [100.0, 200.0], [103.0, 204.0], 8.0));
        assert_eq!(own.pointer_for(0), None);

        // Non-finite inputs are rejected cleanly.
        assert!(!own.try_rearm_unclaimed_move(0, 3, [f32::NAN, 0.0], [50.0, 0.0], 8.0));
        assert!(!own.try_rearm_unclaimed_move(0, 3, [0.0, 0.0], [50.0, 0.0], -1.0));

        // Dragging past min_delta_px re-arms slot 0 cleanly.
        assert!(own.try_rearm_unclaimed_move(0, 3, [100.0, 200.0], [112.0, 200.0], 8.0));
        assert_eq!(own.pointer_for(0), Some(3));
        assert_eq!(own.owner_of(3), Some(0));
    }
}
