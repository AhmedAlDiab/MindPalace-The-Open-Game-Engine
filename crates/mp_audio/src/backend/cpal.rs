//! Host output using the device's native sample format and sample rate.

use crate::{AudioError, CHANNELS, MixState, StereoFrame, backend::StreamFlags};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(crate) struct CpalStream {
    stream: Stream,
    flags: Arc<StreamFlags>,
}

impl CpalStream {
    pub(crate) fn open(
        mut state: MixState,
        flags: Arc<StreamFlags>,
    ) -> Result<(Self, u32), AudioError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or(AudioError::NoOutputDevice)?;
        let supported = device
            .default_output_config()
            .map_err(|error| AudioError::Backend(error.to_string()))?;
        let sample_format = supported.sample_format();
        let sample_rate = supported.sample_rate();
        let channels = usize::from(supported.channels());
        if channels == 0 {
            return Err(AudioError::Backend(
                "audio output device reported zero channels".into(),
            ));
        }
        state.mixer_mut().set_sample_rate(sample_rate);
        let actual_rate = state.mixer().sample_rate();
        let config = StreamConfig::from(supported);
        let error_flags = Arc::clone(&flags);
        let error_callback = move |error| {
            // cpal may invoke this on a real-time thread. Atomics are sufficient;
            // logging and error-string construction stay on the game thread.
            handle_stream_error(&error, &error_flags);
        };

        let stream = match sample_format {
            SampleFormat::I8 => build::<i8>(device, config, channels, state, error_callback)?,
            SampleFormat::I16 => build::<i16>(device, config, channels, state, error_callback)?,
            SampleFormat::I32 => build::<i32>(device, config, channels, state, error_callback)?,
            SampleFormat::I64 => build::<i64>(device, config, channels, state, error_callback)?,
            SampleFormat::U8 => build::<u8>(device, config, channels, state, error_callback)?,
            SampleFormat::U16 => build::<u16>(device, config, channels, state, error_callback)?,
            SampleFormat::U32 => build::<u32>(device, config, channels, state, error_callback)?,
            SampleFormat::U64 => build::<u64>(device, config, channels, state, error_callback)?,
            SampleFormat::F32 => build::<f32>(device, config, channels, state, error_callback)?,
            SampleFormat::F64 => build::<f64>(device, config, channels, state, error_callback)?,
            format => return Err(AudioError::UnsupportedSampleFormat(format)),
        };
        Ok((Self { stream, flags }, actual_rate))
    }

    pub(crate) fn pause(&self) -> Result<(), AudioError> {
        self.stream
            .pause()
            .map_err(|error| AudioError::Backend(error.to_string()))
    }

    pub(crate) fn resume(&self) -> Result<(), AudioError> {
        self.stream
            .play()
            .map_err(|error| AudioError::Backend(error.to_string()))?;
        self.flags.disconnected.store(false, Ordering::Release);
        self.flags.running.store(true, Ordering::Release);
        Ok(())
    }
}

/// Handle a `cpal` stream error callback without heap allocation.
///
/// [`cpal::ErrorKind::Xrun`] (buffer underrun/overrun) is treated as recoverable
/// so transient audio glitches do not permanently latch `disconnected = true`.
fn handle_stream_error(error: &cpal::Error, flags: &StreamFlags) {
    if matches!(error.kind(), cpal::ErrorKind::Xrun) {
        return;
    }
    flags.disconnected.store(true, Ordering::Release);
    flags.running.store(false, Ordering::Release);
}

fn build<T>(
    device: cpal::Device,
    config: StreamConfig,
    channels: usize,
    mut state: MixState,
    error_callback: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |output: &mut [T], _info| {
                state.process_commands();
                for chunk in output.chunks_mut(channels) {
                    let frame = state.next_frame();
                    write_device_frame(chunk, frame);
                }
            },
            error_callback,
            None,
        )
        .map_err(|error| AudioError::Backend(error.to_string()))
}

#[inline]
fn write_device_frame<T>(output: &mut [T], frame: StereoFrame)
where
    T: SizedSample + FromSample<f32>,
{
    if output.is_empty() {
        return;
    }
    if output.len() == 1 {
        output[0] = T::from_sample((frame.left + frame.right) * 0.5);
        return;
    }
    output[0] = T::from_sample(frame.left);
    output[1] = T::from_sample(frame.right);
    // Device buffers are fully overwritten even when they have more than two
    // channels. CHANNELS documents the source layout, not the device layout.
    for sample in &mut output[CHANNELS..] {
        *sample = T::from_sample(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_underrun_is_recoverable_while_other_errors_disconnect() {
        let flags = StreamFlags::new();
        flags.running.store(true, Ordering::Release);
        flags.disconnected.store(false, Ordering::Release);

        handle_stream_error(&cpal::Error::new(cpal::ErrorKind::Xrun), &flags);
        assert!(
            !flags.disconnected.load(Ordering::Acquire),
            "Xrun must not latch disconnected"
        );
        assert!(
            flags.running.load(Ordering::Acquire),
            "Xrun must keep stream running"
        );

        handle_stream_error(
            &cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable),
            &flags,
        );
        assert!(flags.disconnected.load(Ordering::Acquire));
        assert!(!flags.running.load(Ordering::Acquire));
    }
}
