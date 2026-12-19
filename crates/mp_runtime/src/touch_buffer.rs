//! Inline FIFO for input deferred while world time is frozen.
use crate::TouchEvent;

const CAPACITY: usize = 64;

pub(crate) struct TouchBuffer {
    events: [Option<TouchEvent>; CAPACITY],
    head: usize,
    len: usize,
    dropped: u32,
}

impl TouchBuffer {
    pub(crate) fn new() -> Self {
        Self {
            events: [None; CAPACITY],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    // Drop the oldest sample on overflow: a terminal `Up`/`Cancel` during
    // hitstop must never be lost, or the drag sticks after resume.
    pub(crate) fn push(&mut self, event: TouchEvent) {
        if self.len == CAPACITY {
            self.events[self.head] = None;
            self.head = (self.head + 1) % CAPACITY;
            self.len -= 1;
            self.dropped = self.dropped.saturating_add(1);
        }
        self.events[(self.head + self.len) % CAPACITY] = Some(event);
        self.len += 1;
    }

    pub(crate) fn pop(&mut self) -> Option<TouchEvent> {
        if self.len == 0 {
            return None;
        }
        let event = self.events[self.head].take();
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        event
    }

    pub(crate) fn clear(&mut self) {
        while self.pop().is_some() {}
    }

    /// Samples discarded because the buffer was full.
    pub(crate) fn dropped(&self) -> u32 {
        self.dropped
    }
}
