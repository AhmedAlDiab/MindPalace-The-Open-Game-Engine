//! Fixed-capacity deterministic sensor/trigger overlap tracker (`0` heap allocs during `step`).

use crate::body::BodyId;

/// Maximum simultaneous `(sensor, other)` overlap pairs tracked per step.
pub const MAX_SENSOR_PAIRS: usize = 512;

/// Maximum [`TriggerEvent`] entries emitted during one step.
pub const MAX_TRIGGER_EVENTS: usize = 1024;

/// Lifecycle phase of a sensor/trigger overlap between two bodies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TriggerEventKind {
    /// Overlap started during the current step.
    Enter,
    /// Overlap persisted from the previous step.
    Stay,
    /// Overlap ended during the current step.
    Exit,
}

/// Deterministic sensor/trigger event emitted by [`crate::PhysicsWorld2D::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerEvent {
    /// Lifecycle transition kind.
    pub kind: TriggerEventKind,
    /// Identifier of the body with `is_sensor == true`.
    pub sensor: BodyId,
    /// Identifier of the overlapping body.
    pub other: BodyId,
}

/// Pre-allocated double-buffered overlap tracker for sensor bodies.
pub(crate) struct SensorTracker {
    prev: Box<[(BodyId, BodyId); MAX_SENSOR_PAIRS]>,
    prev_len: usize,
    curr: Box<[(BodyId, BodyId); MAX_SENSOR_PAIRS]>,
    curr_len: usize,
    events: Box<[TriggerEvent; MAX_TRIGGER_EVENTS]>,
    event_len: usize,
    dropped_pairs: u32,
}

impl SensorTracker {
    /// Allocate fixed-capacity storage for sensor pairs and trigger events.
    pub(crate) fn new() -> Self {
        let zero_pair = (BodyId(0), BodyId(0));
        let zero_event = TriggerEvent {
            kind: TriggerEventKind::Enter,
            sensor: BodyId(0),
            other: BodyId(0),
        };
        Self {
            prev: Box::new([zero_pair; MAX_SENSOR_PAIRS]),
            prev_len: 0,
            curr: Box::new([zero_pair; MAX_SENSOR_PAIRS]),
            curr_len: 0,
            events: Box::new([zero_event; MAX_TRIGGER_EVENTS]),
            event_len: 0,
            dropped_pairs: 0,
        }
    }

    /// Clear current-step buffers before narrowphase detection.
    pub(crate) fn begin_step(&mut self) {
        self.curr_len = 0;
        self.event_len = 0;
        self.dropped_pairs = 0;
    }

    /// Record an overlap `(sensor, other)` without duplicates or heap allocations.
    pub(crate) fn record_pair(&mut self, sensor: BodyId, other: BodyId) {
        for &pair in &self.curr[..self.curr_len] {
            if pair == (sensor, other) {
                return;
            }
        }
        if self.curr_len < MAX_SENSOR_PAIRS {
            self.curr[self.curr_len] = (sensor, other);
            self.curr_len += 1;
        } else {
            self.dropped_pairs = self.dropped_pairs.saturating_add(1);
        }
    }

    /// Diff current overlaps against previous overlaps and emit sorted [`TriggerEvent`]s.
    pub(crate) fn finalize_step(&mut self) {
        sort_pairs(&mut self.curr[..self.curr_len]);

        let mut i = 0usize;
        let mut j = 0usize;
        while i < self.prev_len && j < self.curr_len {
            let p = self.prev[i];
            let c = self.curr[j];
            if p == c {
                self.push_event(TriggerEventKind::Stay, c.0, c.1);
                i += 1;
                j += 1;
            } else if p < c {
                self.push_event(TriggerEventKind::Exit, p.0, p.1);
                i += 1;
            } else {
                self.push_event(TriggerEventKind::Enter, c.0, c.1);
                j += 1;
            }
        }
        while i < self.prev_len {
            let p = self.prev[i];
            self.push_event(TriggerEventKind::Exit, p.0, p.1);
            i += 1;
        }
        while j < self.curr_len {
            let c = self.curr[j];
            self.push_event(TriggerEventKind::Enter, c.0, c.1);
            j += 1;
        }

        sort_events(&mut self.events[..self.event_len]);
        self.prev[..self.curr_len].copy_from_slice(&self.curr[..self.curr_len]);
        self.prev_len = self.curr_len;
    }

    /// Return the trigger events produced by the most recent `step`.
    pub(crate) fn events(&self) -> &[TriggerEvent] {
        &self.events[..self.event_len]
    }

    fn push_event(&mut self, kind: TriggerEventKind, sensor: BodyId, other: BodyId) {
        if self.event_len < MAX_TRIGGER_EVENTS {
            self.events[self.event_len] = TriggerEvent {
                kind,
                sensor,
                other,
            };
            self.event_len += 1;
        }
    }
}

fn sort_pairs(pairs: &mut [(BodyId, BodyId)]) {
    for i in 1..pairs.len() {
        let key = pairs[i];
        let mut j = i;
        while j > 0 && pairs[j - 1] > key {
            pairs[j] = pairs[j - 1];
            j -= 1;
        }
        pairs[j] = key;
    }
}

fn sort_events(events: &mut [TriggerEvent]) {
    for i in 1..events.len() {
        let key = events[i];
        let key_ord = (key.sensor, key.other, key.kind);
        let mut j = i;
        while j > 0
            && (
                events[j - 1].sensor,
                events[j - 1].other,
                events[j - 1].kind,
            ) > key_ord
        {
            events[j] = events[j - 1];
            j -= 1;
        }
        events[j] = key;
    }
}

#[cfg(test)]
#[path = "sensor_tests.rs"]
mod tests;
