//! Process-wide first-error latch for `wgpu` validation failures.
//!
//! Validation errors can surface either through an explicit error scope or
//! asynchronously through the device's uncaptured error handler. Both paths
//! funnel here so callers and tests can observe the first failure without
//! changing every draw signature to return a `Result`.

use std::sync::{Mutex, MutexGuard};

static GPU_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<String>> {
    GPU_ERROR
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Log `message` and latch it only when no error is recorded yet.
///
/// The first error wins so cascades of derived validation failures cannot
/// hide the root cause while later errors are still visible in the log.
pub(crate) fn store_gpu_error(message: String) {
    log::error!("{message}");
    let mut latch = lock();
    if latch.is_none() {
        *latch = Some(message);
    }
}

/// Return a copy of the latched error without clearing it.
pub fn first_gpu_error() -> Option<String> {
    lock().clone()
}

/// Return and clear the latched error.
pub fn take_gpu_error() -> Option<String> {
    let mut latch = lock();
    latch.take()
}

/// Run `create` inside a validation error scope and latch any failure.
///
/// The created value is returned even when validation reports an error so
/// callers keep deterministic control flow. A clean scope leaves the latch
/// untouched.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn capture_validation<T>(device: &wgpu::Device, label: &str, create: impl FnOnce() -> T) -> T {
    pollster::block_on(capture_validation_async(device, label, create))
}

/// Run a synchronous operation in a validation scope, then await its verdict.
/// Returns the created value and latches failures just like the native helper.
pub async fn capture_validation_async<T>(
    device: &wgpu::Device,
    label: &str,
    create: impl FnOnce() -> T,
) -> T {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let value = create();
    let pending = scope.pop();
    if let Some(error) = pending.await {
        store_gpu_error(format!("{label}: {error}"));
    }
    value
}
