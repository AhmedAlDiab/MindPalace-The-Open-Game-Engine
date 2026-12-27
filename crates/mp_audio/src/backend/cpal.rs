//! Host output using the device's native sample format and sample rate.

use crate::{AudioError, CHANNELS, MixState, StereoFrame, backend::StreamFlags};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(crate) struct CpalStream(Stream);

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
        let error_callback = move |_error| {
            // cpal may invoke this on a real-time thread. Atomics are sufficient;
            // logging and error-string construction stay on the game thread.
            error_flags.disconnected.store(true, Ordering::Release);
            error_flags.running.store(false, Ordering::Release);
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
        Ok((Self(stream), actual_rate))
    }

    pub(crate) fn pause(&self) -> Result<(), AudioError> {
        self.0
            .pause()
            .map_err(|error| AudioError::Backend(error.to_string()))
    }

    pub(crate) fn resume(&self) -> Result<(), AudioError> {
        self.0
            .play()
            .map_err(|error| AudioError::Backend(error.to_string()))
    }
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
