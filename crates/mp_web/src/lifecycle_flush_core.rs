//! Portable lifecycle flush deferral state machine shared by wasm32 and host tests.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mp_runtime::GameApp;

use crate::host_storage::{self, WebStoragePort};

/// Browser lifecycle event normalized for storage flushing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LifecycleEventKind {
    /// Document `visibilitychange` event.
    VisibilityChange { hidden: bool },
    /// Window `pagehide` event with bfcache `persisted` flag.
    PageHide { persisted: bool },
    /// Window `beforeunload` event.
    BeforeUnload,
}

/// Highest-severity deferred flush queued while `GameApp` is borrowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PendingFlush {
    /// No deferred flush pending.
    #[default]
    None,
    /// Hidden or bfcache-persisted flush pending.
    Hidden,
    /// Terminal unload flush pending.
    Unload,
}

impl PendingFlush {
    /// Combine two flush modes without downgrading `Unload` to `Hidden`.
    pub(crate) fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unload, _) | (_, Self::Unload) => Self::Unload,
            (Self::Hidden, _) | (_, Self::Hidden) => Self::Hidden,
            (Self::None, Self::None) => Self::None,
        }
    }
}

/// Tracks deferred lifecycle flushes across borrow contention and drains them safely.
#[derive(Clone, Default)]
pub(crate) struct LifecycleFlushCore {
    pending: Rc<Cell<PendingFlush>>,
}

impl LifecycleFlushCore {
    /// Create a clean core with no pending flush.
    pub(crate) fn new() -> Self {
        Self {
            pending: Rc::new(Cell::new(PendingFlush::None)),
        }
    }

    /// Inspect the currently queued flush severity.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn pending(&self) -> PendingFlush {
        self.pending.get()
    }

    /// Handle one lifecycle event, deferring if `app` is currently borrowed.
    ///
    /// Storage errors are logged rather than propagated so lifecycle callbacks
    /// never panic the RAF loop or corrupt `RefCell` borrow state.
    pub(crate) fn handle_event(
        &self,
        event: LifecycleEventKind,
        app: &RefCell<GameApp>,
        port: &impl WebStoragePort,
    ) {
        let incoming = match event {
            LifecycleEventKind::VisibilityChange { hidden: false } => return,
            LifecycleEventKind::VisibilityChange { hidden: true }
            | LifecycleEventKind::PageHide { persisted: true } => PendingFlush::Hidden,
            LifecycleEventKind::PageHide { persisted: false }
            | LifecycleEventKind::BeforeUnload => PendingFlush::Unload,
        };
        if let Ok(mut app_mut) = app.try_borrow_mut() {
            let mode = self.pending.replace(PendingFlush::None).merge(incoming);
            let result = match mode {
                PendingFlush::None => Ok(()),
                PendingFlush::Hidden => host_storage::flush_storage_hidden(&mut app_mut, port),
                PendingFlush::Unload => host_storage::flush_storage_unload(&mut app_mut, port),
            };
            if let Err(err) = result {
                host_storage::warn_storage(&format!("lifecycle storage flush failed: {err}"));
            }
        } else {
            self.pending.set(self.pending.get().merge(incoming));
        }
    }

    /// Drain any flush deferred during borrow contention.
    ///
    /// Returns `true` if a deferred flush was executed, or `false` when clean.
    pub(crate) fn drain_deferred(&self, app: &mut GameApp, port: &impl WebStoragePort) -> bool {
        match self.pending.replace(PendingFlush::None) {
            PendingFlush::None => false,
            PendingFlush::Hidden => {
                if let Err(err) = host_storage::flush_storage_hidden(app, port) {
                    host_storage::warn_storage(&format!(
                        "deferred hidden storage flush failed: {err}"
                    ));
                }
                true
            }
            PendingFlush::Unload => {
                if let Err(err) = host_storage::flush_storage_unload(app, port) {
                    host_storage::warn_storage(&format!(
                        "deferred unload storage flush failed: {err}"
                    ));
                }
                true
            }
        }
    }
}

#[cfg(test)]
#[path = "lifecycle_flush_core_tests.rs"]
mod tests;
