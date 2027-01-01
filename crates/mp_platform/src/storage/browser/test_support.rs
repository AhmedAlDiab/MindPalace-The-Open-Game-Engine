//! Serialized shared string storage with deterministic enumeration and fault seams.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::{BrowserStorageBacking, StorageError};

#[derive(Default)]
pub(super) struct State {
    pub values: BTreeMap<String, String>,
    pub enumeration: Option<Vec<Option<String>>>,
    pub missing: Option<String>,
    pub fail: Option<&'static str>,
    pub calls: usize,
    pub reads: usize,
    pub sets: usize,
}

#[derive(Clone, Default)]
pub(super) struct Backing(pub Arc<Mutex<State>>);

impl Backing {
    pub fn insert(&self, key: &str, value: &str) {
        self.0
            .lock()
            .unwrap()
            .values
            .insert(key.into(), value.into());
    }

    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.0.lock().unwrap().values.clone()
    }
}

fn check(state: &mut State, operation: &str) -> Result<(), StorageError> {
    state.calls += 1;
    if state.fail == Some(operation) {
        Err(StorageError::Io(format!(
            "injected browser {operation} failure"
        )))
    } else {
        Ok(())
    }
}

impl BrowserStorageBacking for Backing {
    fn length(&self) -> Result<u32, StorageError> {
        let mut state = self.0.lock().unwrap();
        check(&mut state, "length")?;
        Ok(state
            .enumeration
            .as_ref()
            .map_or(state.values.len(), Vec::len) as u32)
    }

    fn key(&self, index: u32) -> Result<Option<String>, StorageError> {
        let mut state = self.0.lock().unwrap();
        check(&mut state, "key")?;
        Ok(match &state.enumeration {
            Some(keys) => keys.get(index as usize).cloned().flatten(),
            None => state.values.keys().nth(index as usize).cloned(),
        })
    }

    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        let mut state = self.0.lock().unwrap();
        check(&mut state, "get")?;
        state.reads += 1;
        Ok(if state.missing.as_deref() == Some(key) {
            None
        } else {
            state.values.get(key).cloned()
        })
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), StorageError> {
        let mut state = self.0.lock().unwrap();
        check(&mut state, "set")?;
        state.sets += 1;
        state.values.insert(key.into(), value.into());
        Ok(())
    }

    fn remove_item(&self, key: &str) -> Result<(), StorageError> {
        let mut state = self.0.lock().unwrap();
        check(&mut state, "remove")?;
        state.values.remove(key);
        Ok(())
    }
}
