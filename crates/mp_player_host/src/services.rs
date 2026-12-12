//! Host request delivery shared by platform hosts and CPU tests.
use mp_platform::{EngineShim, PlatformServices};
pub use mp_runtime::host_requests::drain_storage;
use mp_runtime::{GameApp, HapticRequest, StorageRequest};

pub fn drain_platform(app: &mut GameApp, shim: &EngineShim<impl PlatformServices>) {
    for request in app.take_haptics() {
        match request {
            HapticRequest::Kind(kind) => shim.haptics().play(kind),
            HapticRequest::Primitive {
                primitive,
                intensity,
            } => {
                shim.haptics().play_primitive(primitive, intensity);
            }
        }
    }
    for request in app.take_storage_requests() {
        match request {
            StorageRequest::Read { key } => shim.storage_read(&key),
            StorageRequest::Save { key, value } => shim.storage_save(&key, &value),
            StorageRequest::Delete { key } => shim.storage_delete(&key),
            StorageRequest::List => shim.storage().list(),
            StorageRequest::Flush => shim.storage().flush(),
        }
    }
}
