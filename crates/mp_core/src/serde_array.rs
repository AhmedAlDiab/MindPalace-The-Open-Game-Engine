//! Zero-allocation Serde adapter for fixed-size arrays `[T; N]` of any length.
//!
//! Standard `serde` derives only support arrays up to length 32. Annotate a
//! struct field with `#[serde(with = "mp_core::serde_array")]` (or
//! `mp_runtime::prelude::serde_array`) to serialize and deserialize arrays such
//! as `[u8; 224]` or `[[f32; 2]; 640]` with zero heap allocations.

use std::fmt;
use std::marker::PhantomData;
use std::mem::MaybeUninit;

use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Serialize a fixed-size array `[T; N]` as a JSON/binary tuple without heap allocation.
pub fn serialize<S, T, const N: usize>(array: &[T; N], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    let mut tuple = serializer.serialize_tuple(N)?;
    for item in array {
        tuple.serialize_element(item)?;
    }
    tuple.end()
}

/// Deserialize a fixed-size array `[T; N]` without heap allocation.
///
/// Drops any partially initialized elements if an element fails to deserialize
/// or if the input sequence is shorter than `N`.
pub fn deserialize<'de, D, T, const N: usize>(deserializer: D) -> Result<[T; N], D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct ArrayVisitor<T, const N: usize>(PhantomData<fn() -> [T; N]>);

    struct PartialGuard<T, const N: usize> {
        slots: [MaybeUninit<T>; N],
        initialized: usize,
    }

    impl<T, const N: usize> Drop for PartialGuard<T, N> {
        fn drop(&mut self) {
            for slot in &mut self.slots[..self.initialized] {
                // SAFETY: slots[..self.initialized] were initialized by `slot.write(...)`.
                unsafe {
                    slot.assume_init_drop();
                }
            }
        }
    }

    impl<'de, T, const N: usize> Visitor<'de> for ArrayVisitor<T, N>
    where
        T: Deserialize<'de>,
    {
        type Value = [T; N];

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array of length {N}")
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut guard = PartialGuard {
                // SAFETY: an array of `MaybeUninit<T>` requires no initialization.
                slots: unsafe { MaybeUninit::<[MaybeUninit<T>; N]>::uninit().assume_init() },
                initialized: 0,
            };
            for idx in 0..N {
                let value = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(idx, &self))?;
                guard.slots[idx].write(value);
                guard.initialized = idx + 1;
            }
            // Mark all elements moved out before transmuting/reading so `Drop` won't double-drop.
            let len = guard.initialized;
            debug_assert_eq!(len, N);
            guard.initialized = 0;
            // SAFETY: every slot in `0..N` was written exactly once above, and
            // `guard.initialized` is now 0 so `PartialGuard::drop` is a no-op.
            let out = unsafe {
                std::ptr::read(&guard.slots as *const [MaybeUninit<T>; N] as *const [T; N])
            };
            Ok(out)
        }
    }

    deserializer.deserialize_tuple(N, ArrayVisitor(PhantomData))
}

#[cfg(test)]
#[path = "serde_array_tests.rs"]
mod tests;
