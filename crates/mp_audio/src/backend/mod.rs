//! Platform stream implementations. No backend allocates in its data callback.

#[cfg(target_os = "android")]
mod android;
#[cfg(all(
    feature = "desktop-cpal",
    not(any(
        target_os = "android",
        all(target_arch = "wasm32", target_os = "unknown")
    ))
))]
mod cpal;
#[cfg(any(target_os = "android", test))]
mod negotiation;
#[cfg(any(target_os = "android", test))]
mod stop;

use crate::AudioError;
#[cfg(any(
    target_os = "android",
    all(
        feature = "desktop-cpal",
        not(all(target_arch = "wasm32", target_os = "unknown"))
    )
))]
use crate::MixState;
#[cfg(target_os = "android")]
use android::AndroidStream;
#[cfg(all(
    feature = "desktop-cpal",
    not(any(
        target_os = "android",
        all(target_arch = "wasm32", target_os = "unknown")
    ))
))]
use cpal::CpalStream;
#[cfg(all(
    feature = "desktop-cpal",
    not(any(
        target_os = "android",
        all(target_arch = "wasm32", target_os = "unknown")
    ))
))]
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
    #[cfg(all(
        feature = "desktop-cpal",
        not(any(
            target_os = "android",
            all(target_arch = "wasm32", target_os = "unknown")
        ))
    ))]
    Cpal(CpalStream),
    Null,
}

impl Backend {
    #[cfg(all(
        feature = "desktop-cpal",
        not(any(
            target_os = "android",
            all(target_arch = "wasm32", target_os = "unknown")
        ))
    ))]
    pub(crate) fn open(
        state: MixState,
        flags: Arc<StreamFlags>,
    ) -> Result<(Self, u32, u32), AudioError> {
        CpalStream::open(state, flags).map(|(stream, rate)| (Self::Cpal(stream), rate, 0))
    }

    #[cfg(target_os = "android")]
    pub(crate) fn open(
        state: *mut MixState,
        flags: &StreamFlags,
    ) -> Result<(Self, u32, u32), AudioError> {
        AndroidStream::open(state, flags)
            .map(|(stream, rate, latency)| (Self::Android(stream), rate, latency))
    }

    pub(crate) fn kind(&self) -> BackendKind {
        match self {
            #[cfg(target_os = "android")]
            Self::Android(_) => BackendKind::AAudio,
            #[cfg(all(
                feature = "desktop-cpal",
                not(any(
                    target_os = "android",
                    all(target_arch = "wasm32", target_os = "unknown")
                ))
            ))]
            Self::Cpal(_) => BackendKind::Cpal,
            Self::Null => BackendKind::Null,
        }
    }

    /// `(sample_rate, latency_frames)` after the stream last opened.
    ///
    /// Host and null backends report `(0, 0)`; the handle keeps its own rate.
    pub(crate) fn stream_timing(&self) -> (u32, u32) {
        match self {
            #[cfg(target_os = "android")]
            Self::Android(stream) => (stream.sample_rate(), stream.latency_frames()),
            #[cfg(all(
                feature = "desktop-cpal",
                not(any(
                    target_os = "android",
                    all(target_arch = "wasm32", target_os = "unknown")
                ))
            ))]
            Self::Cpal(_) => (0, 0),
            Self::Null => (0, 0),
        }
    }

    pub(crate) fn pause(&mut self) -> Result<(), AudioError> {
        match self {
            #[cfg(target_os = "android")]
            Self::Android(stream) => stream.pause(),
            #[cfg(all(
                feature = "desktop-cpal",
                not(any(
                    target_os = "android",
                    all(target_arch = "wasm32", target_os = "unknown")
                ))
            ))]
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
            #[cfg(all(
                feature = "desktop-cpal",
                not(all(target_arch = "wasm32", target_os = "unknown"))
            ))]
            Self::Cpal(stream) => stream.resume(),
            Self::Null => Ok(()),
        }
    }
}
