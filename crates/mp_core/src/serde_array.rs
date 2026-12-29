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
mod tests {
    use super::*;
    use serde::de::{self, value::Error as DeError};
    use serde::ser::SerializeTuple;

    struct VecSeqSer {
        values: Vec<u64>,
    }

    impl SerializeTuple for &mut VecSeqSer {
        type Ok = ();
        type Error = DeError;
        fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), DeError> {
            let mut single = U64Ser;
            self.values.push(value.serialize(&mut single)?);
            Ok(())
        }
        fn end(self) -> Result<(), DeError> {
            Ok(())
        }
    }

    struct U64Ser;
    impl Serializer for &mut U64Ser {
        type Ok = u64;
        type Error = DeError;
        type SerializeSeq = serde::ser::Impossible<u64, DeError>;
        type SerializeTuple = serde::ser::Impossible<u64, DeError>;
        type SerializeTupleStruct = serde::ser::Impossible<u64, DeError>;
        type SerializeTupleVariant = serde::ser::Impossible<u64, DeError>;
        type SerializeMap = serde::ser::Impossible<u64, DeError>;
        type SerializeStruct = serde::ser::Impossible<u64, DeError>;
        type SerializeStructVariant = serde::ser::Impossible<u64, DeError>;
        fn serialize_bool(self, _: bool) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_i8(self, _: i8) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_i16(self, _: i16) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_i32(self, _: i32) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_i64(self, _: i64) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_u8(self, v: u8) -> Result<u64, DeError> {
            Ok(u64::from(v))
        }
        fn serialize_u16(self, _: u16) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_u32(self, _: u32) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_u64(self, v: u64) -> Result<u64, DeError> {
            Ok(v)
        }
        fn serialize_f32(self, v: f32) -> Result<u64, DeError> {
            Ok(u64::from(v.to_bits()))
        }
        fn serialize_f64(self, _: f64) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_char(self, _: char) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_str(self, _: &str) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_none(self) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_unit(self) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
        ) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<u64, DeError> {
            unimplemented!()
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, DeError> {
            unimplemented!()
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, DeError> {
            unimplemented!()
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, DeError> {
            unimplemented!()
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, DeError> {
            unimplemented!()
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, DeError> {
            unimplemented!()
        }
        fn serialize_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStruct, DeError> {
            unimplemented!()
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, DeError> {
            unimplemented!()
        }
    }

    impl Serializer for &mut VecSeqSer {
        type Ok = ();
        type Error = DeError;
        type SerializeSeq = serde::ser::Impossible<(), DeError>;
        type SerializeTuple = Self;
        type SerializeTupleStruct = serde::ser::Impossible<(), DeError>;
        type SerializeTupleVariant = serde::ser::Impossible<(), DeError>;
        type SerializeMap = serde::ser::Impossible<(), DeError>;
        type SerializeStruct = serde::ser::Impossible<(), DeError>;
        type SerializeStructVariant = serde::ser::Impossible<(), DeError>;
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, DeError> {
            Ok(self)
        }
        fn serialize_bool(self, _: bool) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_i8(self, _: i8) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_i16(self, _: i16) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_i32(self, _: i32) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_i64(self, _: i64) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_u8(self, _: u8) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_u16(self, _: u16) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_u32(self, _: u32) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_u64(self, _: u64) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_f32(self, _: f32) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_f64(self, _: f64) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_char(self, _: char) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_str(self, _: &str) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_none(self) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_unit(self) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
        ) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<(), DeError> {
            unimplemented!()
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, DeError> {
            unimplemented!()
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, DeError> {
            unimplemented!()
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, DeError> {
            unimplemented!()
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, DeError> {
            unimplemented!()
        }
        fn serialize_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStruct, DeError> {
            unimplemented!()
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, DeError> {
            unimplemented!()
        }
    }

    #[test]
    fn round_trips_large_arrays_and_rejects_wrong_length() {
        let mut data = [0u8; 224];
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = (i as u8).wrapping_mul(3).wrapping_add(7);
        }
        let mut ser = VecSeqSer { values: Vec::new() };
        serialize(&data, &mut ser).unwrap();
        assert_eq!(ser.values.len(), 224);

        let de =
            de::value::SeqDeserializer::<_, DeError>::new(ser.values.into_iter().map(|v| v as u8));
        let decoded: [u8; 224] = deserialize(de).unwrap();
        assert_eq!(decoded, data);

        let short = de::value::SeqDeserializer::<_, DeError>::new([1u8, 2, 3].into_iter());
        assert!(deserialize::<_, u8, 224>(short).is_err());

        let mut floats = [0.0f32; 640];
        floats[0] = 1.5;
        floats[639] = 99.0;
        let de_f = de::value::SeqDeserializer::<_, DeError>::new(floats.into_iter());
        let decoded_f: [f32; 640] = deserialize(de_f).unwrap();
        assert_eq!(decoded_f, floats);
    }
}
