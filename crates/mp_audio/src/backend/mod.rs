//! Platform stream implementations. No backend allocates in its data callback.

#[cfg(target_os = "android")]
mod android;
#[cfg(not(target_os = "android"))]
mod cpal;

use crate::{AudioError, MixState};
#[cfg(target_os = "android")]
use android::AndroidStream;
#[cfg(not(target_os = "android"))]
use cpal::CpalStream;
#[cfg(not(target_os = "android"))]
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Flags shared with platform callbacks through stable pointers.
///
/// The error callback only writes `disconnected`; all stream cleanup is done by
/// the game thread. The flags are `Arc`-owned by `AudioHandle`, so moving the
/// handle does not invalidate this pointer.
pub(crate) struct StreamFlags {
    pub(crate) disconnected: AtomicBool,
    pub(crate) running: AtomicBool,
}

impl StreamFlags {
    pub(crate) fn new() -> Self {
        Self {
            disconnected: AtomicBool::new(false),
            running: AtomicBool::new(false),
        }
    }
}

/// The stream technology selected by [`AudioHandle`](crate::AudioHandle).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackendKind {
    /// Android's native low-latency AAudio API.
    AAudio,
    /// The host device's default output through `cpal`.
    Cpal,
    /// No device; suitable for servers and deterministic tests.
    Null,
}

pub(crate) enum Backend {
    #[cfg(target_os = "android")]
    Android(AndroidStream),
    #[cfg(not(target_os = "android"))]
    Cpal(CpalStream),
    Null,
}

impl Backend {
    #[cfg(not(target_os = "android"))]
    pub(crate) fn open(
        state: MixState,
        flags: Arc<StreamFlags>,
    ) -> Result<(Self, u32), AudioError> {
        CpalStream::open(state, flags).map(|(stream, rate)| (Self::Cpal(stream), rate))
    }

    #[cfg(target_os = "android")]
    pub(crate) fn open(
        state: *mut MixState,
        flags: &StreamFlags,
    ) -> Result<(Self, u32), AudioError> {
        AndroidStream::open(state, flags).map(|(stream, rate)| (Self::Android(stream), rate))
    }

    pub(crate) fn kind(&self) -> BackendKind {
        match self {
            #[cfg(target_os = "android")]
            Self::Android(_) => BackendKind::AAudio,
            #[cfg(not(target_os = "android"))]
            Self::Cpal(_) => BackendKind::Cpal,
            Self::Null => BackendKind::Null,
        }
    }

    pub(crate) fn pause(&mut self) -> Result<(), AudioError> {
        match self {
            #[cfg(target_os = "android")]
            Self::Android(stream) => stream.pause(),
            #[cfg(not(target_os = "android"))]
            Self::Cpal(stream) => stream.pause(),
            Self::Null => Ok(()),
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn resume(
        &mut self,
        state: *mut MixState,
        flags: &StreamFlags,
    ) -> Result<(), AudioError> {
        match self {
            Self::Android(stream) => stream.resume(state, flags),
            Self::Null => Ok(()),
        }
    }

    #[cfg(not(target_os = "android"))]
    pub(crate) fn resume(&mut self) -> Result<(), AudioError> {
        match self {
            Self::Cpal(stream) => stream.resume(),
            Self::Null => Ok(()),
        }
    }
}
