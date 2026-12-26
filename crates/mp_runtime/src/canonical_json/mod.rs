//! `serde_json::to_value` with non-finite floats preserved.
//!
//! JSON numbers cannot hold NaN or infinity, and `serde_json` silently turns
//! them into `null`. That would make a component holding NaN hash the same as
//! one holding a real `null`, hiding divergence from replay checks. This
//! serializer tags those values as `{"$non_finite": "nan" | "inf" | "-inf"}`,
//! matching `mp_script::state_sync` so they stay distinct from real strings.

mod mapping;
mod sequence;
#[cfg(test)]
mod tests;

use serde::ser::{self, Serialize};
use serde_json::{Error, Map, Number, Value};

use mapping::MapValue;
use sequence::SeqValue;

/// Serialise `value` to a [`Value`], preserving non-finite floats.
pub fn to_value<T>(value: &T) -> Result<Value, Error>
where
    T: Serialize + ?Sized,
{
    value.serialize(Canonical)
}

fn non_finite_tag(kind: &str) -> Value {
    let mut map = Map::new();
    map.insert("$non_finite".to_owned(), Value::String(kind.to_owned()));
    Value::Object(map)
}

fn number(value: f64) -> Value {
    match Number::from_f64(value) {
        Some(number) => Value::Number(number),
        None if value.is_nan() => non_finite_tag("nan"),
        None if value.is_sign_positive() => non_finite_tag("inf"),
        None => non_finite_tag("-inf"),
    }
}

/// Shared entry point for every nested value.
struct Canonical;

impl ser::Serializer for Canonical {
    type Ok = Value;
    type Error = Error;
    type SerializeSeq = SeqValue;
    type SerializeTuple = SeqValue;
    type SerializeTupleStruct = SeqValue;
    type SerializeTupleVariant = SeqValue;
    type SerializeMap = MapValue;
    type SerializeStruct = MapValue;
    type SerializeStructVariant = MapValue;

    fn serialize_bool(self, value: bool) -> Result<Value, Error> {
        Ok(Value::Bool(value))
    }

    fn serialize_i8(self, value: i8) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_i16(self, value: i16) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_i32(self, value: i32) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_i64(self, value: i64) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_i128(self, value: i128) -> Result<Value, Error> {
        i64::try_from(value)
            .map(Value::from)
            .map_err(|_| ser::Error::custom("i128 out of range for JSON"))
    }

    fn serialize_u8(self, value: u8) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_u16(self, value: u16) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_u32(self, value: u32) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_u64(self, value: u64) -> Result<Value, Error> {
        Ok(Value::from(value))
    }

    fn serialize_u128(self, value: u128) -> Result<Value, Error> {
        u64::try_from(value)
            .map(Value::from)
            .map_err(|_| ser::Error::custom("u128 out of range for JSON"))
    }

    fn serialize_f32(self, value: f32) -> Result<Value, Error> {
        Ok(number(f64::from(value)))
    }

    fn serialize_f64(self, value: f64) -> Result<Value, Error> {
        Ok(number(value))
    }

    fn serialize_char(self, value: char) -> Result<Value, Error> {
        Ok(Value::String(value.to_string()))
    }

    fn serialize_str(self, value: &str) -> Result<Value, Error> {
        Ok(Value::String(value.to_owned()))
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<Value, Error> {
        Ok(Value::Array(
            value.iter().map(|byte| Value::from(*byte)).collect(),
        ))
    }

    fn serialize_none(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }

    fn serialize_some<T>(self, value: &T) -> Result<Value, Error>
    where
        T: Serialize + ?Sized,
    {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, Error> {
        Ok(Value::Null)
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, Error> {
        Ok(Value::String(variant.to_owned()))
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, value: &T) -> Result<Value, Error>
    where
        T: Serialize + ?Sized,
    {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, Error>
    where
        T: Serialize + ?Sized,
    {
        let mut map = Map::new();
        map.insert(variant.to_owned(), value.serialize(Canonical)?);
        Ok(Value::Object(map))
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<SeqValue, Error> {
        Ok(SeqValue::default())
    }

    fn serialize_tuple(self, _len: usize) -> Result<SeqValue, Error> {
        Ok(SeqValue::default())
    }

    fn serialize_tuple_struct(self, _name: &'static str, _len: usize) -> Result<SeqValue, Error> {
        Ok(SeqValue::default())
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<SeqValue, Error> {
        Ok(SeqValue::variant(variant))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<MapValue, Error> {
        Ok(MapValue::default())
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<MapValue, Error> {
        Ok(MapValue::default())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<MapValue, Error> {
        Ok(MapValue::variant(variant))
    }
}
