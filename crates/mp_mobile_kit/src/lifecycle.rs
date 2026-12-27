//! Auto-resume lifecycle controller binding `VersionedSave<T>` to `LifecycleEvent`.

use mp_platform::LifecycleEvent;
use mp_runtime::save::{MigrationTable, SaveError, VersionedSave, peek_version_bytes};
use mp_runtime::{GameApp, MemoryStorage, StorageRequest};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Decode `bytes` expecting `expected` version, calling `migrate(found, bytes)`
/// when the stored envelope carries a different version.
pub fn decode_versioned_or_migrate<T, F>(
    bytes: &[u8],
    expected: u32,
    migrate: F,
) -> Result<T, SaveError>
where
    T: DeserializeOwned,
    F: FnOnce(u32, &[u8]) -> Result<T, SaveError>,
{
    let found = peek_version_bytes(bytes)?;
    if found == expected {
        VersionedSave::<T>::from_bytes(bytes)?.into_checked(expected)
    } else {
        migrate(found, bytes)
    }
}

/// Persisted auto-resume slot that saves deterministically on `Pause`, `Stop`, and `Destroy`.
#[derive(Clone, Copy, Debug)]
pub struct AutoResumeSlot<'a, T> {
    key: &'a str,
    version: u32,
    _marker: core::marker::PhantomData<T>,
}

impl<'a, T> AutoResumeSlot<'a, T> {
    /// Create a new instance.
    pub const fn new(key: &'a str, version: u32) -> Self {
        Self {
            key,
            version,
            _marker: core::marker::PhantomData,
        }
    }

    /// Key.
    pub const fn key(&self) -> &'a str {
        self.key
    }

    /// Version.
    pub const fn version(&self) -> u32 {
        self.version
    }
}

impl<'a, T: DeserializeOwned> AutoResumeSlot<'a, T> {
    /// Load and validate (or migrate) from `MemoryStorage`.
    pub fn load<F>(&self, storage: &MemoryStorage, migrate: F) -> Result<Option<T>, SaveError>
    where
        F: FnOnce(u32, &[u8]) -> Result<T, SaveError>,
    {
        match storage.get(self.key) {
            Some(bytes) => Ok(Some(decode_versioned_or_migrate(
                bytes,
                self.version,
                migrate,
            )?)),
            None => Ok(None),
        }
    }

    /// Load from `MemoryStorage`, migrating older versions declaratively via `table`.
    pub fn load_migrated(
        &self,
        storage: &MemoryStorage,
        table: &MigrationTable<'_>,
    ) -> Result<Option<T>, SaveError> {
        match storage.get(self.key) {
            Some(bytes) => Ok(Some(VersionedSave::from_bytes_migrated(
                bytes,
                self.version,
                table,
            )?)),
            None => Ok(None),
        }
    }
}

impl<'a, T: Serialize> AutoResumeSlot<'a, T> {
    /// Persist `value` immediately to `MemoryStorage` and enqueue host save + flush.
    ///
    /// Returns `Ok(true)` if both storage write and host queue requests succeeded,
    /// `Ok(false)` if the host storage request queue was saturated, or `Err` on
    /// serialization/quota failure (never panics).
    pub fn save_now(&self, app: &mut GameApp, value: &T) -> Result<bool, SaveError> {
        let bytes = VersionedSave::new(self.version, value).to_bytes()?;
        app.storage_mut().set(self.key, &bytes)?;
        let queued_save = app.request_storage(StorageRequest::Save {
            key: self.key.to_owned(),
            value: bytes,
        });
        let queued_flush = app.request_storage(StorageRequest::Flush);
        Ok(queued_save && queued_flush)
    }

    /// Persist on `LifecycleEvent::{Pause, Stop, Destroy}`; no-op on other events.
    pub fn on_lifecycle(
        &self,
        event: LifecycleEvent,
        app: &mut GameApp,
        value: &T,
    ) -> Result<bool, SaveError> {
        match event {
            LifecycleEvent::Pause | LifecycleEvent::Stop | LifecycleEvent::Destroy => {
                self.save_now(app, value)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct V1 {
        score: u32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct V2 {
        score: u32,
        level: u32,
    }

    fn empty_app() -> GameApp {
        let scene = serde_json::from_str(
            r#"{"version":1,"name":"life","canvas":{"width":320,"height":480,"background":[0,0,0,1]},"root_entities":[]}"#,
        )
        .unwrap();
        GameApp::from_scene(scene, 42).unwrap()
    }

    #[test]
    fn migrates_v1_to_v2_and_persists_only_on_background_events() {
        let mut app = empty_app();
        let slot_v1: AutoResumeSlot<'_, V1> = AutoResumeSlot::new("run_state", 1);
        assert!(
            !slot_v1
                .on_lifecycle(LifecycleEvent::Resume, &mut app, &V1 { score: 9 })
                .unwrap()
        );
        assert!(app.storage().is_empty());
        assert!(
            slot_v1
                .on_lifecycle(LifecycleEvent::Pause, &mut app, &V1 { score: 9 })
                .unwrap()
        );
        assert!(app.storage().get("run_state").is_some());

        let slot_v2: AutoResumeSlot<'_, V2> = AutoResumeSlot::new("run_state", 2);
        let migrated = slot_v2
            .load(app.storage(), |found, bytes| {
                assert_eq!(found, 1);
                let old = VersionedSave::<V1>::from_bytes_expecting(bytes, 1)?;
                Ok(V2 {
                    score: old.score,
                    level: 1,
                })
            })
            .unwrap()
            .unwrap();
        assert_eq!(migrated, V2 { score: 9, level: 1 });
        assert!(decode_versioned_or_migrate::<V2, _>(b"{bad", 2, |_, _| unreachable!()).is_err());
    }

    #[test]
    fn save_now_returns_error_when_storage_key_invalid() {
        let mut app = empty_app();
        let bad: AutoResumeSlot<'_, V1> = AutoResumeSlot::new("bad key!", 1);
        assert!(bad.save_now(&mut app, &V1 { score: 1 }).is_err());
    }

    #[test]
    fn load_migrated_upgrades_v1_to_v2_declaratively() {
        use mp_runtime::save::MigrationStep;

        fn v1_to_v2(mut value: serde_json::Value) -> Result<serde_json::Value, String> {
            let obj = value.as_object_mut().ok_or("expected object")?;
            obj.insert("level".into(), serde_json::json!(1));
            Ok(value)
        }

        const STEPS: &[MigrationStep] = &[MigrationStep {
            from: 1,
            to: 2,
            apply: v1_to_v2,
        }];
        let table = MigrationTable::new(STEPS);

        let mut app = empty_app();
        let slot_v1: AutoResumeSlot<'_, V1> = AutoResumeSlot::new("run_state", 1);
        slot_v1.save_now(&mut app, &V1 { score: 12 }).unwrap();

        let slot_v2: AutoResumeSlot<'_, V2> = AutoResumeSlot::new("run_state", 2);
        let loaded = slot_v2.load_migrated(app.storage(), &table).unwrap();
        assert_eq!(
            loaded,
            Some(V2 {
                score: 12,
                level: 1
            })
        );
    }
}
