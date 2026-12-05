//! Stable, sortable entity identifiers used for deterministic snapshots.

use core::fmt;

/// Monotonic identifier assigned to an entity. Snapshots sort by this value so
/// two runs of the same simulation serialise byte-for-byte identically.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StableId(pub u64);

impl StableId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl fmt::Display for StableId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u64> for StableId {
    fn from(raw: u64) -> Self {
        Self(raw)
    }
}

/// Allocates monotonically increasing `StableId`s. Never recycles.
#[derive(Clone, Debug, Default)]
pub struct StableIdAllocator {
    next: u64,
}

impl StableIdAllocator {
    pub fn new(first: u64) -> Self {
        Self { next: first }
    }

    pub fn allocate(&mut self) -> StableId {
        let id = StableId(self.next);
        self.next = self.next.wrapping_add(1);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_monotonic() {
        let mut alloc = StableIdAllocator::new(1);
        let a = alloc.allocate();
        let b = alloc.allocate();
        assert!(a < b);
        assert_eq!(a.raw(), 1);
        assert_eq!(b.raw(), 2);
    }

    #[test]
    fn ids_sort_numerically() {
        let mut ids = vec![StableId(10), StableId(2), StableId(33)];
        ids.sort();
        assert_eq!(ids, vec![StableId(2), StableId(10), StableId(33)]);
    }
}
