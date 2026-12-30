//! Opt-in serialized singleton resources preserved across scene reloads and snapshots.

use std::any::{Any, TypeId};
use std::collections::BTreeMap;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::GameApp;

/// Type-erased JSON codec registered for a singleton resource on [`GameApp`].
#[derive(Clone, Copy)]
pub(crate) struct SerializedResourceCodec {
    type_id: TypeId,
    serialize: fn(&dyn Any) -> Option<Value>,
    deserialize: fn(&Value) -> Option<Box<dyn Any + Send + Sync>>,
}

impl SerializedResourceCodec {
    fn of<T: Serialize + DeserializeOwned + Send + Sync + 'static>() -> Self {
        Self {
            type_id: TypeId::of::<T>(),
            serialize: |any| {
                let value = any.downcast_ref::<T>()?;
                serde_json::to_value(value).ok()
            },
            deserialize: |json| {
                let value: T = serde_json::from_value(json.clone()).ok()?;
                Some(Box::new(value))
            },
        }
    }
}

impl GameApp {
    /// Register an opt-in singleton resource type to be included in snapshots under `"resources"`.
    ///
    /// When no serialized resources are registered, snapshot JSON omits `"resources"` completely
    /// so existing scenes and determinism hashes stay byte-identical.
    pub fn register_serialized_resource<T: Serialize + DeserializeOwned + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
    ) {
        self.serialized_resources
            .insert(name.into(), SerializedResourceCodec::of::<T>());
    }

    /// Serialize all registered singleton resources that are currently present on this app.
    pub fn snapshot_serialized_resources(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        for (name, codec) in &self.serialized_resources {
            if let Some(boxed) = self.resources.get(&codec.type_id)
                && let Some(value) = (codec.serialize)(boxed.as_ref())
            {
                out.insert(name.clone(), value);
            }
        }
        out
    }

    /// Restore registered singleton resources from a snapshot `"resources"` map.
    ///
    /// Returns the number of resources successfully deserialized and inserted.
    pub fn restore_serialized_resources(&mut self, map: &BTreeMap<String, Value>) -> usize {
        let mut restored = 0usize;
        for (name, value) in map {
            if let Some(codec) = self.serialized_resources.get(name)
                && let Some(boxed) = (codec.deserialize)(value)
            {
                self.resources.insert(codec.type_id, boxed);
                restored += 1;
            }
        }
        restored
    }
}

#[cfg(test)]
#[path = "serialized_resources_tests.rs"]
mod tests;
