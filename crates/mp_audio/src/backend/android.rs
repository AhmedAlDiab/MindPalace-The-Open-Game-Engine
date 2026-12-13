//! Direct Android AAudio FFI with callback-safe disconnect handling.

use crate::{AudioError, CHANNELS, DEFAULT_SAMPLE_RATE, MixState, backend::StreamFlags};
use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::atomic::Ordering;

const AAUDIO_OK: i32 = 0;
const AAUDIO_DIRECTION_OUTPUT: i32 = 0;
const AAUDIO_SHARING_MODE_EXCLUSIVE: i32 = 0;
const AAUDIO_SHARING_MODE_SHARED: i32 = 1;
use super::negotiation::{AAUDIO_FORMAT_PCM_FLOAT, negotiate};
const AAUDIO_PERFORMANCE_MODE_LOW_LATENCY: i32 = 12;
const AAUDIO_CALLBACK_RESULT_CONTINUE: i32 = 0;
const AAUDIO_STREAM_STATE_UNINITIALIZED: i32 = 0;
const AAUDIO_STREAM_STATE_STOPPING: i32 = 7;
/// Upper bound spent waiting for a stopped stream to settle before closing it.
const STOP_TIMEOUT_NANOS: i64 = 200_000_000;
const AAUDIO_ERROR_TIMEOUT: i32 = -885;

#[repr(C)]
struct AAudioStreamBuilder {
    _private: [u8; 0],
}
#[repr(C)]
struct AAudioStream {
    _private: [u8; 0],
}

type DataCallback =
    Option<unsafe extern "C" fn(*mut AAudioStream, *mut c_void, *mut c_void, i32) -> i32>;
type ErrorCallback = Option<unsafe extern "C" fn(*mut AAudioStream, *mut c_void, i32)>;

#[link(name = "aaudio")]
unsafe extern "C" {
    fn AAudio_createStreamBuilder(builder: *mut *mut AAudioStreamBuilder) -> i32;
    fn AAudioStreamBuilder_delete(builder: *mut AAudioStreamBuilder) -> i32;
    fn AAudioStreamBuilder_setDirection(builder: *mut AAudioStreamBuilder, direction: i32);
    fn AAudioStreamBuilder_setSampleRate(builder: *mut AAudioStreamBuilder, sample_rate: i32);
    fn AAudioStreamBuilder_setChannelCount(builder: *mut AAudioStreamBuilder, channels: i32);
    fn AAudioStreamBuilder_setFormat(builder: *mut AAudioStreamBuilder, format: i32);
    fn AAudioStreamBuilder_setSharingMode(builder: *mut AAudioStreamBuilder, mode: i32);
    fn AAudioStreamBuilder_setPerformanceMode(builder: *mut AAudioStreamBuilder, mode: i32);
    fn AAudioStreamBuilder_setDataCallback(
        builder: *mut AAudioStreamBuilder,
        callback: DataCallback,
        user_data: *mut c_void,
    );
    fn AAudioStreamBuilder_setErrorCallback(
        builder: *mut AAudioStreamBuilder,
        callback: ErrorCallback,
        user_data: *mut c_void,
    );
    fn AAudioStreamBuilder_openStream(
        builder: *mut AAudioStreamBuilder,
        stream: *mut *mut AAudioStream,
    ) -> i32;
    fn AAudioStream_getFramesPerBurst(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_setBufferSizeInFrames(stream: *mut AAudioStream, frames: i32) -> i32;
    fn AAudioStream_getBufferSizeInFrames(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getChannelCount(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getFormat(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getSampleRate(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_requestStart(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_requestStop(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getState(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_waitForStateChange(
        stream: *mut AAudioStream,
        current_state: i32,
        next_state: *mut i32,
        timeout_nanos: i64,
    ) -> i32;
    fn AAudioStream_close(stream: *mut AAudioStream) -> i32;
}

pub(crate) struct AndroidStream {
    stream: *mut AAudioStream,
    sample_rate: u32,
    latency_frames: u32,
}

// SAFETY: AAudio permits stream control from a non-callback thread. The pointer
// is uniquely owned, and AudioHandle serializes pause/resume/drop through &mut.
unsafe impl Send for AndroidStream {}

impl AndroidStream {
    pub(crate) fn open(
        state: *mut MixState,
        flags: &StreamFlags,
    ) -> Result<(Self, u32, u32), AudioError> {
        let mut builder = ptr::null_mut();
        // SAFETY: builder is a valid out-pointer and remains valid until the
        // matching builder delete below.
        let result = unsafe { AAudio_createStreamBuilder(&mut builder) };
        if result != AAUDIO_OK || builder.is_null() {
            return Err(AudioError::BackendCode(result));
        }

        // SAFETY: builder was created successfully. `state` is a raw pointer to
        // the `UnsafeCell`-owned MixState, so its address is stable for the whole
        // handle lifetime. `flags` is Arc-owned by AudioHandle and outlives the
        // stream. Neither is dereferenced here; only addresses are registered.
        unsafe {
            AAudioStreamBuilder_setDirection(builder, AAUDIO_DIRECTION_OUTPUT);
            AAudioStreamBuilder_setSampleRate(builder, DEFAULT_SAMPLE_RATE as i32);
            AAudioStreamBuilder_setChannelCount(builder, CHANNELS as i32);
            AAudioStreamBuilder_setFormat(builder, AAUDIO_FORMAT_PCM_FLOAT);
            AAudioStreamBuilder_setPerformanceMode(builder, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
            AAudioStreamBuilder_setDataCallback(builder, Some(data_callback), state.cast());
            AAudioStreamBuilder_setErrorCallback(
                builder,
                Some(error_callback),
                (flags as *const StreamFlags as *mut StreamFlags).cast(),
            );
        }

        // SAFETY: the builder remains live for both attempts. Only successful
        // opens are queried and rejected streams are closed before retrying.
        let output = unsafe {
            negotiate(
                |exclusive| {
                    let mut stream = ptr::null_mut();
                    AAudioStreamBuilder_setSharingMode(
                        builder,
                        if exclusive {
                            AAUDIO_SHARING_MODE_EXCLUSIVE
                        } else {
                            AAUDIO_SHARING_MODE_SHARED
                        },
                    );
                    let result = AAudioStreamBuilder_openStream(builder, &mut stream);
                    if result != AAUDIO_OK || stream.is_null() {
                        if !stream.is_null() {
                            AAudioStream_close(stream);
                        }
                        return Err(AudioError::BackendCode(result));
                    }
                    Ok((
                        stream,
                        AAudioStream_getFormat(stream),
                        AAudioStream_getChannelCount(stream),
                        AAudioStream_getSampleRate(stream),
                    ))
                },
                |stream| {
                    AAudioStream_close(stream);
                },
            )
        };
        // SAFETY: both attempts have finished with the uniquely owned builder.
        unsafe { AAudioStreamBuilder_delete(builder) };
        let (stream, sample_rate) = output?;

        // SAFETY: stream is open and valid for synchronous property queries.
        // A two-burst capacity bounds latency while leaving one burst of slack.
        let burst = unsafe { AAudioStream_getFramesPerBurst(stream) };
        if burst > 0 {
            // SAFETY: `stream` is valid and has not been started yet, so
            // resizing the buffer on this control thread is thread-safe. AAudio
            // may choose a smaller actual capacity on older devices.
            unsafe {
                AAudioStream_setBufferSizeInFrames(stream, burst.saturating_mul(2));
            }
        }
        // SAFETY: `stream` is open and valid; the getter is a plain property
        // read and may be called before start. This is the buffer the device
        // actually uses, which is what "heard later" means — not burst times
        // capacity.
        let latency = unsafe { AAudioStream_getBufferSizeInFrames(stream) };
        let latency_frames = if latency > 0 {
            latency as u32
        } else {
            burst.max(0) as u32 * 2
        };
        // The mixer sample rate is applied by `resume` after `close`, never
        // while a callback may be running.
        Ok((
            Self {
                stream,
                sample_rate,
                latency_frames,
            },
            sample_rate,
            latency_frames,
        ))
    }

    /// Output sample rate this stream was opened at.
    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Device buffer depth reported by AAudio.
    pub(crate) fn latency_frames(&self) -> u32 {
        self.latency_frames
    }

    pub(crate) fn pause(&mut self) -> Result<(), AudioError> {
        // Pause is a full stop/close on Android. Resume reopens the stream on
        // this same control thread, so no callback ever owns stream teardown.
        self.close();
        Ok(())
    }

    pub(crate) fn resume(
        &mut self,
        state: *mut MixState,
        flags: &StreamFlags,
    ) -> Result<(), AudioError> {
        let disconnected = flags.disconnected.load(Ordering::Acquire);
        if self.stream.is_null() || disconnected {
            self.close();
            // Stop, close, and reopen happen here on the game/control thread,
            // never in error_callback. The existing command ring and voices
            // remain in the same stable `UnsafeCell<MixState>` allocation.
            let (replacement, sample_rate, _latency) = Self::open(state, flags)?;
            // SAFETY: `close()` above stopped and closed the previous stream, and
            // the replacement has not been started, so no AAudio callback can be
            // reading the state. This is the only `&mut MixState` on the control
            // thread; the audio thread only creates one inside its callback.
            unsafe { (*state).mixer_mut().set_sample_rate(sample_rate) };
            *self = replacement;
            flags.disconnected.store(false, Ordering::Release);
        }
        if !self.stream.is_null()
            && !flags.disconnected.load(Ordering::Acquire)
            && flags.running.load(Ordering::Acquire)
        {
            // Already running (for example a duplicate Resume event). Requesting
            // start again is unnecessary and may return an error on some devices.
            return Ok(());
        }
        // SAFETY: stream is valid and start is requested outside callbacks.
        check(unsafe { AAudioStream_requestStart(self.stream) })
    }

    fn close(&mut self) {
        if self.stream.is_null() {
            return;
        }
        // SAFETY: this is the uniquely owned stream. Stop and close are called
        // by AudioHandle's game thread. AAudioStream_close drains the stream's
        // data callbacks before returning; MixState remains live until then,
        // even if the bounded wait for the asynchronous stop times out.
        unsafe {
            AAudioStream_requestStop(self.stream);
            let mut next_state = AAUDIO_STREAM_STATE_UNINITIALIZED;
            if AAudioStream_getState(self.stream) == AAUDIO_STREAM_STATE_STOPPING {
                let result = AAudioStream_waitForStateChange(
                    self.stream,
                    AAUDIO_STREAM_STATE_STOPPING,
                    &mut next_state,
                    STOP_TIMEOUT_NANOS,
                );
                if result == AAUDIO_ERROR_TIMEOUT {
                    log::warn!("AAudio stop timed out after 200 ms; closing stream");
                }
            }
            AAudioStream_close(self.stream);
        }
        self.stream = ptr::null_mut();
    }
}

impl Drop for AndroidStream {
    fn drop(&mut self) {
        self.close();
    }
}

fn check(result: i32) -> Result<(), AudioError> {
    if result == AAUDIO_OK {
        Ok(())
    } else {
        Err(AudioError::BackendCode(result))
    }
}

unsafe extern "C" fn data_callback(
    _stream: *mut AAudioStream,
    user_data: *mut c_void,
    audio_data: *mut c_void,
    frames: i32,
) -> c_int {
    if frames <= 0 || audio_data.is_null() || user_data.is_null() {
        return AAUDIO_CALLBACK_RESULT_CONTINUE;
    }
    let Some(samples) = (frames as usize)
        .checked_mul(CHANNELS)
        .filter(|n| *n <= isize::MAX as usize / size_of::<f32>())
    else {
        return AAUDIO_CALLBACK_RESULT_CONTINUE;
    };
    // SAFETY: AAudio guarantees user_data is the stable MixState pointer passed
    // to the builder, callbacks are serialized, and audio_data points to at
    // least frames * 2 writable f32 values for this floating-point stereo
    // stream. The state outlives the stream because AudioHandle drops fields in
    // declaration order (backend before state).
    unsafe {
        let state = &mut *user_data.cast::<MixState>();
        let output = std::slice::from_raw_parts_mut(audio_data.cast::<f32>(), samples);
        state.process_interleaved(output);
    }
    AAUDIO_CALLBACK_RESULT_CONTINUE
}

unsafe extern "C" fn error_callback(
    _stream: *mut AAudioStream,
    user_data: *mut c_void,
    error: i32,
) {
    if error != AAUDIO_OK {
        // SAFETY: user_data is the stable StreamFlags pointer supplied above.
        // Only atomic stores occur here. In particular, do not stop, pause,
        // close, or reopen the stream from an AAudio error callback.
        unsafe {
            let flags = &*user_data.cast::<StreamFlags>();
            flags.disconnected.store(true, Ordering::Release);
            flags.running.store(false, Ordering::Release);
        }
    }
}
