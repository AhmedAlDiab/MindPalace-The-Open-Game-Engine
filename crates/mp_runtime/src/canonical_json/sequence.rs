//! Sequence-shaped compounds: tuples, arrays and tuple variants.

use serde::ser::{self, Serialize};
use serde_json::{Error, Map, Value};

use super::Canonical;

/// Collects sequence elements, optionally wrapped in a variant name.
#[derive(Default)]
pub(super) struct SeqValue {
    items: Vec<Value>,
    variant: Option<&'static str>,
}

impl SeqValue {
    pub(super) fn variant(name: &'static str) -> Self {
        Self {
            items: Vec::new(),
            variant: Some(name),
        }
    }

    fn push<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: Serialize + ?Sized,
    {
        self.items.push(value.serialize(Canonical)?);
        Ok(())
    }

    fn finish(self) -> Result<Value, Error> {
        let items = Value::Array(self.items);
        Ok(match self.variant {
            Some(variant) => {
                let mut map = Map::new();
                map.insert(variant.to_owned(), items);
                Value::Object(map)
            }
            None => items,
        })
    }
}

macro_rules! sequence_impl {
    ($trait:ident, $method:ident) => {
        impl ser::$trait for SeqValue {
            type Ok = Value;
            type Error = Error;

            fn $method<T>(&mut self, value: &T) -> Result<(), Error>
            where
                T: Serialize + ?Sized,
            {
                self.push(value)
            }

            fn end(self) -> Result<Value, Error> {
                self.finish()
            }
        }
    };
}

sequence_impl!(SerializeSeq, serialize_element);
sequence_impl!(SerializeTuple, serialize_element);
sequence_impl!(SerializeTupleStruct, serialize_field);
sequence_impl!(SerializeTupleVariant, serialize_field);
