use crate::StereoFrame;
use rtrb::{Producer, PushError};

/// Producer with a lifetime frame count shared across successive tracks.
#[derive(Debug)]
pub struct StreamFeed {
    frames: Producer<StereoFrame>,
    pub(crate) published: u64,
}

impl From<Producer<StereoFrame>> for StreamFeed {
    fn from(frames: Producer<StereoFrame>) -> Self {
        Self {
            frames,
            published: 0,
        }
    }
}

impl StreamFeed {
    pub fn slots(&self) -> usize {
        self.frames.slots()
    }

    pub fn push(&mut self, frame: StereoFrame) -> Result<(), PushError<StereoFrame>> {
        self.frames.push(frame)?;
        self.published += 1;
        Ok(())
    }
}
