//! Opt-in, fixed-capacity audio cue trace buffer for headless verification and perception.
//!
//! Disabled by default so hot-path simulation adds zero heap allocations.

pub use mp_audio::{
    AUDIO_FRAMES_PER_TICK, ClipBank, MAX_AUDIO_VERIFY_FRAMES, OfflineAudioReport,
    render_offline_hash,
};

/// Maximum number of audio cues retained in one trace window.
pub const MAX_AUDIO_TRACE_EVENTS: usize = 64;

/// One deterministic audio trigger recorded during headless simulation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioTraceEvent {
    /// Simulation tick when the cue was triggered.
    pub tick: u64,
    /// Clip index in the active clip bank.
    pub clip_id: u32,
    /// Linear voice gain.
    pub gain: f32,
    /// Pitch multiplier.
    pub pitch: f32,
    /// Whether the cue was flagged as looping.
    pub looping: bool,
}

/// Fixed-capacity ring/log of audio events. Performs zero heap allocations on push.
#[derive(Clone, Debug)]
pub struct AudioTrace {
    enabled: bool,
    events: [Option<AudioTraceEvent>; MAX_AUDIO_TRACE_EVENTS],
    len: usize,
    dropped: u64,
}

impl Default for AudioTrace {
    fn default() -> Self {
        Self::disabled()
    }
}

impl AudioTrace {
    /// Creates a disabled trace buffer that ignores all events at zero cost.
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            events: [None; MAX_AUDIO_TRACE_EVENTS],
            len: 0,
            dropped: 0,
        }
    }

    /// Enables or disables event recording.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Returns whether recording is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Records one audio cue if enabled. Never allocates.
    pub fn record(&mut self, event: AudioTraceEvent) {
        if !self.enabled {
            return;
        }
        if self.len < MAX_AUDIO_TRACE_EVENTS {
            self.events[self.len] = Some(event);
            self.len += 1;
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    /// Clears recorded events without changing the enabled state.
    pub fn clear(&mut self) {
        self.events = [None; MAX_AUDIO_TRACE_EVENTS];
        self.len = 0;
        self.dropped = 0;
    }

    /// Iterates over recorded events in deterministic chronological order.
    pub fn iter(&self) -> impl Iterator<Item = &AudioTraceEvent> {
        self.events[..self.len].iter().filter_map(Option::as_ref)
    }

    /// Number of events currently stored.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True if no events have been recorded.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of events dropped because [`MAX_AUDIO_TRACE_EVENTS`] was full.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_trace_ignores_events_and_enabled_trace_caps_cleanly() {
        let mut trace = AudioTrace::disabled();
        let ev = AudioTraceEvent {
            tick: 1,
            clip_id: 2,
            gain: 0.75,
            pitch: 1.0,
            looping: false,
        };
        trace.record(ev);
        assert!(trace.is_empty());

        trace.set_enabled(true);
        for i in 0..(MAX_AUDIO_TRACE_EVENTS + 3) {
            trace.record(AudioTraceEvent {
                tick: i as u64,
                ..ev
            });
        }
        assert_eq!(trace.len(), MAX_AUDIO_TRACE_EVENTS);
        assert_eq!(trace.dropped(), 3);
        assert_eq!(trace.iter().next().unwrap().tick, 0);
    }
}
