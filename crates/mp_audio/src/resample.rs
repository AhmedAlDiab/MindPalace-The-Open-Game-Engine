//! Streaming linear resampler to the engine's fixed 48 kHz clip rate.
//!
//! Packets arrive in arbitrary sizes, so the resampler carries its fractional
//! read position and the last source frame across calls. That makes
//! `push(a); push(b)` sample-identical to `push(a + b)`, which is what lets
//! [`MusicStream`](crate::stream::MusicStream) resume mid-packet without a
//! cumulative drift or a click at every packet boundary.

use crate::StereoFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutputLimitExceeded;

/// Converts a source stream at `source_rate` into 48 kHz frames.
#[derive(Clone, Copy, Debug)]
pub struct LinearResampler {
    /// Source frames consumed per output frame.
    step: f64,
    /// Read position, relative to the start of the next chunk. Negative values
    /// address [`Self::last`], the final frame of the previous chunk.
    position: f64,
    /// Previously pushed chunk's final frame, used to interpolate index `-1`.
    last: Option<StereoFrame>,
}

impl LinearResampler {
    /// Creates a resampler from `source_rate` to [`DEFAULT_SAMPLE_RATE`].
    ///
    /// [`DEFAULT_SAMPLE_RATE`]: crate::DEFAULT_SAMPLE_RATE
    pub fn new(source_rate: u32) -> Self {
        Self::with_output_rate(source_rate, crate::DEFAULT_SAMPLE_RATE)
    }

    /// Creates a resampler from `source_rate` to `output_rate`.
    ///
    /// A zero `output_rate` falls back to [`DEFAULT_SAMPLE_RATE`].
    ///
    /// [`DEFAULT_SAMPLE_RATE`]: crate::DEFAULT_SAMPLE_RATE
    pub fn with_output_rate(source_rate: u32, output_rate: u32) -> Self {
        let output = if output_rate == 0 {
            crate::DEFAULT_SAMPLE_RATE
        } else {
            output_rate
        };
        let step = if source_rate == 0 {
            1.0
        } else {
            f64::from(source_rate) / f64::from(output)
        };
        Self {
            step,
            position: 0.0,
            last: None,
        }
    }

    /// Whether this resampler is an exact pass-through.
    pub fn is_passthrough(&self) -> bool {
        (self.step - 1.0).abs() < f64::EPSILON
    }

    /// Appends `chunk`'s resampled frames to `out` (appending, never clearing).
    ///
    /// Returns the number of frames appended. A frame whose right-hand
    /// neighbour has not arrived yet is deferred, so interpolation never
    /// straddles a chunk boundary with a clamped sample.
    pub fn push(&mut self, chunk: &[StereoFrame], out: &mut Vec<StereoFrame>) -> usize {
        self.push_limited(chunk, out, usize::MAX)
            .expect("unbounded output limit")
    }

    /// Append at most `limit` frames, returning an error before appending any
    /// frame beyond the cap.
    pub(crate) fn push_limited(
        &mut self,
        chunk: &[StereoFrame],
        out: &mut Vec<StereoFrame>,
        limit: usize,
    ) -> Result<usize, OutputLimitExceeded> {
        let before = out.len();
        if chunk.is_empty() {
            return Ok(0);
        }

        let length = chunk.len();
        let mut position = self.position;
        loop {
            if position >= length as f64 {
                break;
            }
            let index = position.floor();
            let fraction = (position - index) as f32;
            let left_index = index as isize;
            // Stop while the right-hand neighbour is still in the next chunk.
            if fraction > 0.0 && (left_index + 1) as usize >= length {
                break;
            }
            if out.len() - before == limit {
                out.truncate(before);
                return Err(OutputLimitExceeded);
            }
            let left = self.sample(chunk, left_index);
            let right = self.sample(chunk, left_index + 1);
            out.push(StereoFrame::new(
                left.left + (right.left - left.left) * fraction,
                left.right + (right.right - left.right) * fraction,
            ));
            position += self.step;
        }
        self.position = position - length as f64;
        self.last = Some(chunk[length - 1]);
        Ok(out.len() - before)
    }

    /// One source frame, clamping outside `0..length` and mapping `-1` to the
    /// previous chunk's final frame.
    fn sample(&self, chunk: &[StereoFrame], index: isize) -> StereoFrame {
        if index < 0 {
            return self.last.unwrap_or(chunk[0]);
        }
        let index = index as usize;
        if index >= chunk.len() {
            return chunk[chunk.len() - 1];
        }
        chunk[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(count: usize) -> Vec<StereoFrame> {
        (0..count)
            .map(|index| StereoFrame::new(index as f32, -(index as f32)))
            .collect()
    }

    #[test]
    fn passthrough_copies_every_frame() {
        let mut resampler = LinearResampler::new(48_000);
        assert!(resampler.is_passthrough());
        let mut out = Vec::new();
        assert_eq!(resampler.push(&ramp(5), &mut out), 5);
        assert_eq!(out, ramp(5));
    }

    #[test]
    fn half_rate_doubles_the_output_length() {
        let mut resampler = LinearResampler::new(24_000);
        let mut out = Vec::new();
        // The final frame's right-hand neighbour lives in the next chunk, so one
        // frame is deferred; a second push releases it.
        let written = resampler.push(&ramp(10), &mut out);
        assert_eq!(written, 19);
        assert_eq!(out[0], StereoFrame::new(0.0, 0.0));
        assert_eq!(out[1].left, 0.5);
        assert_eq!(out[2].left, 1.0);
        assert_eq!(resampler.push(&ramp(1), &mut out), 2);
        assert_eq!(out.len(), 21);
    }

    #[test]
    fn chunk_splits_are_sample_identical_to_one_push() {
        let source = ramp(64);
        let mut whole = Vec::new();
        LinearResampler::new(44_100).push(&source, &mut whole);

        let mut split = Vec::new();
        let mut resampler = LinearResampler::new(44_100);
        for chunk in source.chunks(7) {
            resampler.push(chunk, &mut split);
        }
        assert_eq!(whole.len(), split.len());
        for (index, (a, b)) in whole.iter().zip(split.iter()).enumerate() {
            assert!(
                (a.left - b.left).abs() < 1.0e-6 && (a.right - b.right).abs() < 1.0e-6,
                "frame {index}: {a:?} vs {b:?}"
            );
        }
    }

    #[test]
    fn downsampling_chunk_splits_are_sample_identical_to_one_push() {
        let source = ramp(64);
        for rate in [96_000, 192_000] {
            let mut whole = Vec::new();
            LinearResampler::new(rate).push(&source, &mut whole);
            for chunk_size in [1, 3] {
                let mut split = Vec::new();
                let mut resampler = LinearResampler::new(rate);
                for chunk in source.chunks(chunk_size) {
                    resampler.push(chunk, &mut split);
                }
                assert_eq!(
                    whole, split,
                    "rate={rate} chunk_size={chunk_size} must match single push"
                );
            }
        }
    }

    #[test]
    fn empty_chunks_do_not_advance_state() {
        let mut resampler = LinearResampler::new(44_100);
        let mut out = Vec::new();
        assert_eq!(resampler.push(&[], &mut out), 0);
        assert!(out.is_empty());
    }

    #[test]
    fn zero_rate_is_treated_as_passthrough() {
        let mut resampler = LinearResampler::new(0);
        assert!(resampler.is_passthrough());
        let mut out = Vec::new();
        assert_eq!(resampler.push(&ramp(3), &mut out), 3);
    }
}

#[test]
fn limited_resample_failure_preserves_prefix_and_state() {
    let mut r = LinearResampler::new(24000);
    let mut out = vec![StereoFrame::SILENCE];
    let old = r.position;
    assert!(
        r.push_limited(&[StereoFrame::new(1., 1.); 2], &mut out, 1)
            .is_err()
    );
    assert_eq!(out, [StereoFrame::SILENCE]);
    assert_eq!((r.position, r.last), (old, None));
}
#[test]
fn limited_resample_exact_capacity_succeeds() {
    assert_eq!(
        LinearResampler::new(24000)
            .push_limited(&[StereoFrame::SILENCE; 2], &mut vec![], 3)
            .unwrap(),
        3
    );
}
#[test]
fn limited_resample_retry_matches_fresh_resampler() {
    let mut r = LinearResampler::new(24000);
    let frames = [StereoFrame::SILENCE, StereoFrame::new(1., 1.)];
    let mut out = vec![];
    let mut fresh = vec![];
    assert!(r.push_limited(&frames, &mut out, 1).is_err());
    r.push(&frames, &mut out);
    LinearResampler::new(24000).push(&frames, &mut fresh);
    assert_eq!(out, fresh);
}
