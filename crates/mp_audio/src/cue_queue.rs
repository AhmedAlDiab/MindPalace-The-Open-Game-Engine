//! Bounded, zero-allocation host-agnostic audio cue trigger queue.
//!
//! Usable from Hybrid 3D, WebAssembly, and custom hosts without requiring the
//! full 2D-only `GameApp` scene audio setup.

use crate::finite;

/// Maximum number of queued audio cues before new triggers are dropped.
pub const MAX_AUDIO_CUES: usize = 64;

/// A single lightweight audio trigger request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioCue {
    /// Caller-defined clip identifier.
    pub clip_id: u32,
    /// Linear gain clamped to `0.0..=1.0`.
    pub gain: f32,
}

/// Fixed-capacity ring buffer of [`AudioCue`] requests (zero heap allocation).
#[derive(Clone, Debug)]
pub struct AudioCueQueue {
    buf: [AudioCue; MAX_AUDIO_CUES],
    head: usize,
    len: usize,
    dropped: u64,
}

impl Default for AudioCueQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioCueQueue {
    /// Creates an empty cue queue.
    pub const fn new() -> Self {
        Self {
            buf: [AudioCue {
                clip_id: 0,
                gain: 0.0,
            }; MAX_AUDIO_CUES],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    /// Enqueues `clip_id` at `gain` (sanitized to finite `0.0..=1.0`).
    ///
    /// Returns `false` and increments [`Self::dropped`] when the queue is full.
    pub fn play(&mut self, clip_id: u32, gain: f32) -> bool {
        if self.len >= MAX_AUDIO_CUES {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let idx = (self.head + self.len) % MAX_AUDIO_CUES;
        self.buf[idx] = AudioCue {
            clip_id,
            gain: finite(gain, 0.0).clamp(0.0, 1.0),
        };
        self.len += 1;
        true
    }

    /// Drains all queued cues in FIFO order without allocating.
    pub fn drain(&mut self, mut f: impl FnMut(AudioCue)) {
        while self.len > 0 {
            let cue = self.buf[self.head];
            self.head = (self.head + 1) % MAX_AUDIO_CUES;
            self.len -= 1;
            f(cue);
        }
    }

    /// Number of cues currently queued.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when no cues are queued.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Total number of cues dropped because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_queue_is_bounded_fifo_and_sanitizes_gain() {
        let mut q = AudioCueQueue::new();
        assert!(q.is_empty());
        assert!(q.play(1, f32::NAN));
        assert!(q.play(2, 5.0));
        assert_eq!(q.len(), 2);

        let mut out = Vec::new();
        q.drain(|c| out.push(c));
        assert!(q.is_empty());
        assert_eq!(
            out[0],
            AudioCue {
                clip_id: 1,
                gain: 0.0
            }
        );
        assert_eq!(
            out[1],
            AudioCue {
                clip_id: 2,
                gain: 1.0
            }
        );

        for i in 0..MAX_AUDIO_CUES {
            assert!(q.play(i as u32, 0.5));
        }
        assert!(!q.play(999, 0.5));
        assert_eq!(q.dropped(), 1);
    }
}
