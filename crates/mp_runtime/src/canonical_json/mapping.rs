//! Map-shaped compounds (maps, structs, struct variants) and their keys.

use serde::ser::{self, Impossible, Serialize};
use serde_json::{Error, Map, Value};

use super::Canonical;

/// Collects keyed fields, optionally wrapped in a variant name.
#[derive(Default)]
pub(super) struct MapValue {
    fields: Map<String, Value>,
    pending_key: Option<String>,
    variant: Option<&'static str>,
}

impl MapValue {
    pub(super) fn variant(name: &'static str) -> Self {
        Self {
            fields: Map::new(),
            pending_key: None,
            variant: Some(name),
        }
    }

    fn insert<T>(&mut self, key: String, value: &T) -> Result<(), Error>
    where
        T: Serialize + ?Sized,
    {
        self.fields.insert(key, value.serialize(Canonical)?);
        Ok(())
    }

    fn finish(self) -> Result<Value, Error> {
        let fields = Value::Object(self.fields);
        Ok(match self.variant {
            Some(variant) => {
                let mut map = Map::new();
                map.insert(variant.to_owned(), fields);
                Value::Object(map)
            }
            None => fields,
        })
    }
}

impl ser::SerializeMap for MapValue {
    type Ok = Value;
    type Error = Error;

    fn serialize_key<T>(&mut self, key: &T) -> Result<(), Error>
    where
        T: Serialize + ?Sized,
    {
        self.pending_key = Some(key.serialize(KeySerializer)?);
        Ok(())
    }

    fn serialize_value<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: Serialize + ?Sized,
    {
        let key = self
            .pending_key
            .take()
            .ok_or_else(|| ser::Error::custom("map value serialised before its key"))?;
        self.insert(key, value)
    }

    fn end(self) -> Result<Value, Error> {
        self.finish()
    }
}

macro_rules! fields_impl {
    ($trait:ident) => {
        impl ser::$trait for MapValue {
            type Ok = Value;
            type Error = Error;

            fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Error>
            where
                T: Serialize + ?Sized,
            {
                self.insert(key.to_owned(), value)
            }

            fn end(self) -> Result<Value, Error> {
                self.finish()
            }
        }
    };
}

fields_impl!(SerializeStruct);
fields_impl!(SerializeStructVariant);

/// Map keys are limited to the scalar types JSON objects can spell.
pub(super) struct KeySerializer;

macro_rules! key_scalars {
    ($($method:ident($ty:ty)),* $(,)?) => {
        $(
            fn $method(self, value: $ty) -> Result<String, Error> {
                Ok(value.to_string())
            }
        )*
    };
}

impl ser::Serializer for KeySerializer {
    type Ok = String;
    type Error = Error;
    type SerializeSeq = Impossible<String, Error>;
    type SerializeTuple = Impossible<String, Error>;
    type SerializeTupleStruct = Impossible<String, Error>;
    type SerializeTupleVariant = Impossible<String, Error>;
    type SerializeMap = Impossible<String, Error>;
    type SerializeStruct = Impossible<String, Error>;
    type SerializeStructVariant = Impossible<String, Error>;

    key_scalars!(
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
    );

    fn serialize_f32(self, value: f32) -> Result<String, Error> {
        Ok(f64::from(value).to_string())
    }

    fn serialize_f64(self, value: f64) -> Result<String, Error> {
        Ok(value.to_string())
    }

    fn serialize_char(self, value: char) -> Result<String, Error> {
        Ok(value.to_string())
    }

    fn serialize_str(self, value: &str) -> Result<String, Error> {
        Ok(value.to_owned())
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<String, Error> {
        Err(ser::Error::custom("byte map keys are unsupported"))
    }

    fn serialize_none(self) -> Result<String, Error> {
        Err(ser::Error::custom("null map keys are unsupported"))
    }

    fn serialize_some<T>(self, value: &T) -> Result<String, Error>
    where
        T: Serialize + ?Sized,
    {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<String, Error> {
        Err(ser::Error::custom("unit map keys are unsupported"))
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<String, Error> {
        Err(ser::Error::custom("struct map keys are unsupported"))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<String, Error> {
        Ok(variant.to_owned())
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, value: &T) -> Result<String, Error>
    where
        T: Serialize + ?Sized,
    {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<String, Error>
    where
        T: Serialize + ?Sized,
    {
        Err(ser::Error::custom("enum map keys are unsupported"))
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Error> {
        Err(ser::Error::custom("sequence map keys are unsupported"))
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Error> {
        Err(ser::Error::custom("tuple map keys are unsupported"))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Error> {
        Err(ser::Error::custom("struct map keys are unsupported"))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Error> {
        Err(ser::Error::custom("enum map keys are unsupported"))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Error> {
        Err(ser::Error::custom("map map keys are unsupported"))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Error> {
        Err(ser::Error::custom("struct map keys are unsupported"))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Error> {
        Err(ser::Error::custom("enum map keys are unsupported"))
    }
}
