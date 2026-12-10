//! Device-latency-aware playback clock for scheduling and visual sync.
//!
//! A game that fires a shot on the same tick as a sound needs to know *when the
//! listener hears it*, not when the mixer produced the samples. The callback
//! counts frames as it renders them; [`AudioClock::audible_time_us`] subtracts
//! the device's buffered frames (read from `AAudioStream_getBufferSizeInFrames`
//! on Android) and an optional calibration offset.
//!
//! All arithmetic that crosses a rate boundary uses `i128` intermediates, so a
//! 96 kHz device with a large buffer cannot overflow or truncate toward zero.

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

/// Microseconds in one second, as `i128` for exact division.
const MICROS_PER_SECOND: i128 = 1_000_000;

/// Frames rendered by the device, minus buffering and calibration.
///
/// The audio callback only performs one relaxed `fetch_add` per buffer. Every
/// getter is safe to call from the game thread at any time.
#[derive(Debug)]
pub struct AudioClock {
    frames_rendered: AtomicU64,
    latency_frames: AtomicU32,
    calibration_offset_ms: AtomicI32,
    sample_rate: AtomicU32,
}

impl AudioClock {
    /// Creates a clock at `sample_rate` with no known latency.
    pub fn new(sample_rate: u32) -> Self {
        Self {
            frames_rendered: AtomicU64::new(0),
            latency_frames: AtomicU32::new(0),
            calibration_offset_ms: AtomicI32::new(0),
            sample_rate: AtomicU32::new(sample_rate.max(1)),
        }
    }

    /// Records `frames` more device frames. Called from the audio callback.
    pub fn on_frames_rendered(&self, frames: usize) {
        if frames == 0 {
            return;
        }
        let frames = frames as u64;
        self.frames_rendered.fetch_add(frames, Ordering::Relaxed);
    }

    /// Total frames the device has consumed since the stream opened.
    pub fn frames_rendered(&self) -> u64 {
        self.frames_rendered.load(Ordering::Acquire)
    }

    /// Frames still buffered inside the device and therefore not yet audible.
    pub fn latency_frames(&self) -> u32 {
        self.latency_frames.load(Ordering::Acquire)
    }

    /// Sets the device buffer depth in frames.
    ///
    /// Android reads this from `AAudioStream_getBufferSizeInFrames` after the
    /// stream opens; everywhere else it stays zero unless a game measures it.
    pub fn set_latency_frames(&self, frames: u32) {
        self.latency_frames.store(frames, Ordering::Release);
    }

    /// Operator calibration in milliseconds. Positive means the device is late.
    pub fn calibration_offset_ms(&self) -> i32 {
        self.calibration_offset_ms.load(Ordering::Acquire)
    }

    /// Sets the operator calibration offset in milliseconds.
    ///
    /// Positive values mean the device reports frames late (Bluetooth headsets,
    /// TV output), so the audible time moves **earlier** to compensate.
    pub fn set_calibration_offset_ms(&self, millis: i32) {
        self.calibration_offset_ms.store(millis, Ordering::Release);
    }

    /// The device sample rate the clock counts in.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Acquire)
    }

    /// Updates the rate after the device reopens at a different rate.
    pub fn set_sample_rate(&self, sample_rate: u32) {
        self.sample_rate
            .store(sample_rate.max(1), Ordering::Release);
    }

    /// Frames the listener has actually heard, clamped at zero.
    pub fn audible_frames(&self) -> u64 {
        self.frames_rendered()
            .saturating_sub(u64::from(self.latency_frames()))
    }

    /// Audible playback position in microseconds, never negative.
    ///
    /// The result is `audible_frames / rate - calibration`. When latency has not
    /// yet been consumed — the first callback of a stream — the answer is `0`,
    /// never a negative position a scheduler could misread as "already passed".
    pub fn audible_time_us(&self) -> i64 {
        let frames = i128::from(self.audible_frames());
        let rate = i128::from(self.sample_rate().max(1));
        let rendered = frames * MICROS_PER_SECOND / rate;
        let adjusted = rendered - i128::from(self.calibration_offset_ms()) * 1_000;
        adjusted.clamp(0, i128::from(i64::MAX)) as i64
    }

    /// Audible position in seconds, convenient for gameplay code.
    pub fn audible_time_seconds(&self) -> f64 {
        self.audible_time_us() as f64 / 1_000_000.0
    }

    /// Resets the frame counter, e.g. after reopening a stream.
    pub fn reset(&self) {
        self.frames_rendered.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_is_subtracted_from_rendered_frames() {
        let clock = AudioClock::new(48_000);
        clock.on_frames_rendered(1_024);
        clock.set_latency_frames(256);
        assert_eq!(clock.frames_rendered(), 1_024);
        assert_eq!(clock.audible_frames(), 768);
        assert_eq!(clock.audible_time_us(), 16_000);
    }

    #[test]
    fn audible_time_is_clamped_when_latency_exceeds_rendered_frames() {
        let clock = AudioClock::new(48_000);
        clock.on_frames_rendered(64);
        clock.set_latency_frames(512);
        assert_eq!(clock.audible_frames(), 0);
        assert_eq!(clock.audible_time_us(), 0);
        assert_eq!(clock.audible_time_seconds(), 0.0);
    }

    #[test]
    fn positive_calibration_moves_audible_time_earlier() {
        let clock = AudioClock::new(48_000);
        clock.on_frames_rendered(48_000);
        assert_eq!(clock.audible_time_us(), 1_000_000);
        clock.set_calibration_offset_ms(50);
        assert_eq!(clock.audible_time_us(), 950_000);
        // Never below zero, however large the offset.
        clock.set_calibration_offset_ms(5_000);
        assert_eq!(clock.audible_time_us(), 0);
    }

    #[test]
    fn negative_calibration_moves_audible_time_later() {
        let clock = AudioClock::new(48_000);
        clock.on_frames_rendered(48_000);
        clock.set_calibration_offset_ms(-20);
        assert_eq!(clock.audible_time_us(), 1_020_000);
    }

    #[test]
    fn high_sample_rates_do_not_truncate() {
        let clock = AudioClock::new(96_000);
        clock.on_frames_rendered(96_000);
        assert_eq!(clock.audible_time_us(), 1_000_000);
        // One frame at 96 kHz is 10.41 µs; integer maths must not return 0.
        clock.reset();
        clock.on_frames_rendered(1);
        assert_eq!(clock.audible_time_us(), 10);
    }

    #[test]
    fn frames_accumulate_across_callbacks_and_reset_clears() {
        let clock = AudioClock::new(48_000);
        for _ in 0..8 {
            clock.on_frames_rendered(256);
        }
        assert_eq!(clock.frames_rendered(), 2_048);
        clock.set_sample_rate(44_100);
        assert_eq!(clock.sample_rate(), 44_100);
        clock.reset();
        assert_eq!(clock.frames_rendered(), 0);
        assert_eq!(clock.audible_time_us(), 0);
    }
}
