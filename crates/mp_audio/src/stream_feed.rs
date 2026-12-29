use crate::{DEFAULT_SAMPLE_RATE, StereoFrame};
use rtrb::{Producer, PushError};

/// Producer with a lifetime frame count shared across successive tracks.
#[derive(Debug)]
pub struct StreamFeed {
    frames: Producer<StereoFrame>,
    pub(crate) published: u64,
    sample_rate: u32,
}

impl From<Producer<StereoFrame>> for StreamFeed {
    fn from(frames: Producer<StereoFrame>) -> Self {
        Self::with_sample_rate(frames, DEFAULT_SAMPLE_RATE)
    }
}

impl StreamFeed {
    /// Wraps a stream producer tagged with the live device sample rate.
    pub fn with_sample_rate(frames: Producer<StereoFrame>, sample_rate: u32) -> Self {
        Self {
            frames,
            published: 0,
            sample_rate: if sample_rate == 0 {
                DEFAULT_SAMPLE_RATE
            } else {
                sample_rate
            },
        }
    }

    /// Device output sample rate associated with this feed.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(crate) fn set_sample_rate(&mut self, sample_rate: u32) {
        self.sample_rate = if sample_rate == 0 {
            DEFAULT_SAMPLE_RATE
        } else {
            sample_rate
        };
    }

    /// Slots.
    pub fn slots(&self) -> usize {
        self.frames.slots()
    }

    /// Push.
    pub fn push(&mut self, frame: StereoFrame) -> Result<(), PushError<StereoFrame>> {
        self.frames.push(frame)?;
        self.published += 1;
        Ok(())
    }
}
