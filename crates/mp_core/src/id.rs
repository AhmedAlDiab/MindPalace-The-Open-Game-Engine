//! Stable, sortable entity identifiers used for deterministic snapshots.

use core::fmt;

/// Largest handle in the contiguous safe integer range of a double-based VM (`2^53 - 1`).
pub const MAX_EXACT_SCRIPT_ID: u64 = (1_u64 << 53) - 1;

/// Monotonic identifier assigned to an entity. Snapshots sort by this value so
/// two runs of the same simulation serialise byte-for-byte identically.
#[derive(
    Copy,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct StableId(pub u64);

impl StableId {
    /// Create a new instance.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Raw.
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
    /// Create a new instance.
    pub fn new(first: u64) -> Self {
        Self { next: first }
    }

    /// Allocate.
    pub fn allocate(&mut self) -> StableId {
        self.try_allocate().expect("stable id space exhausted")
    }

    /// Allocate without wrapping; u64::MAX is reserved as the exhausted sentinel.
    pub fn try_allocate(&mut self) -> Option<StableId> {
        let next = self.next.checked_add(1)?;
        let id = StableId(self.next);
        self.next = next;
        Some(id)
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
    fn exhaustion_never_wraps_or_allocates_reserved_max() {
        let mut alloc = StableIdAllocator::new(u64::MAX - 1);
        assert_eq!(alloc.try_allocate(), Some(StableId(u64::MAX - 1)));
        assert_eq!(alloc.try_allocate(), None);
        assert_eq!(alloc.try_allocate(), None);
    }

    #[test]
    fn ids_sort_numerically() {
        let mut ids = vec![StableId(10), StableId(2), StableId(33)];
        ids.sort();
        assert_eq!(ids, vec![StableId(2), StableId(10), StableId(33)]);
    }

    #[test]
    fn stable_id_implements_serde() {
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<StableId>();
    }

    #[test]
    fn stable_id_default_works_with_serde_skip() {
        #[derive(serde::Deserialize, Debug, PartialEq, Eq)]
        #[allow(dead_code)]
        struct Record {
            label: String,
            #[serde(skip, default)]
            id: StableId,
        }
        assert_eq!(StableId::default(), StableId(0));
        fn assert_de<T: serde::de::DeserializeOwned>() {}
        assert_de::<Record>();
    }
}
