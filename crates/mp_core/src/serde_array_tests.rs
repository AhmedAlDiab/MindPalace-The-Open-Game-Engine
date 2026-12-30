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
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, DeError> {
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
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, DeError> {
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

    let de = de::value::SeqDeserializer::<_, DeError>::new(ser.values.into_iter().map(|v| v as u8));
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
