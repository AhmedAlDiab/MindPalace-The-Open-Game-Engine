//! Inline entity registration and activity; never mutates the ECS.
use mp_core::StableId;

#[derive(Clone, Debug)]
/// Entity pool.
pub struct EntityPool<const N: usize> {
    slots: [Option<StableId>; N],
    active: [bool; N],
    next: usize,
}

impl<const N: usize> Default for EntityPool<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> EntityPool<N> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            slots: [None; N],
            active: [false; N],
            next: 0,
        }
    }
    /// Registers an inactive slot. Duplicate IDs and a full table return false.
    pub fn register(&mut self, id: StableId) -> bool {
        if self.slots.contains(&Some(id)) {
            return false;
        }
        let Some(index) = self.slots.iter().position(Option::is_none) else {
            return false;
        };
        self.slots[index] = Some(id);
        true
    }
    /// Acquire the next inactive registered ID in round-robin order.
    pub fn acquire(&mut self) -> Option<StableId> {
        if N == 0 {
            return None;
        }
        for offset in 0..N {
            let index = (self.next + offset) % N;
            if let Some(id) = self.slots[index]
                && !self.active[index]
            {
                self.active[index] = true;
                self.next = (index + 1) % N;
                return Some(id);
            }
        }
        None
    }
    /// Release.
    pub fn release(&mut self, id: StableId) -> bool {
        let Some(index) = self.slots.iter().position(|slot| *slot == Some(id)) else {
            return false;
        };
        std::mem::replace(&mut self.active[index], false)
    }
    /// Return `true` if active.
    pub fn is_active(&self, id: StableId) -> bool {
        self.slots
            .iter()
            .position(|slot| *slot == Some(id))
            .is_some_and(|i| self.active[i])
    }
    /// Active IDs always iterate in registration slot order.
    pub fn iter_active(&self) -> impl Iterator<Item = StableId> + '_ {
        self.slots
            .iter()
            .zip(&self.active)
            .filter_map(|(slot, active)| if *active { *slot } else { None })
    }
    /// Active count.
    pub fn active_count(&self) -> usize {
        self.active.iter().filter(|active| **active).count()
    }
    /// Registered count.
    pub fn registered_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }
    /// Reset activity and acquisition order, retaining all registrations.
    pub fn clear(&mut self) {
        self.active.fill(false);
        self.next = 0;
    }
}
