//! Inline FIFO for input deferred while world time is frozen.
use crate::{TouchEvent, TouchPhase};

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

    // On overflow, evict the oldest `Move` first so `Down` and terminal
    // `Up`/`Cancel` events survive whenever possible (preventing stuck drags).
    // Falls back to dropping the oldest entry only when no `Move` is queued.
    pub(crate) fn push(&mut self, event: TouchEvent) {
        if self.len == CAPACITY {
            let evict_offset = (0..self.len)
                .find(|&offset| {
                    self.events[(self.head + offset) % CAPACITY]
                        .is_some_and(|e| e.phase == TouchPhase::Move)
                })
                .unwrap_or(0);
            for i in evict_offset..self.len - 1 {
                let dst = (self.head + i) % CAPACITY;
                let src = (self.head + i + 1) % CAPACITY;
                self.events[dst] = self.events[src];
            }
            self.events[(self.head + self.len - 1) % CAPACITY] = None;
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

    /// Discard non-terminal (`Down`/`Move`) samples while keeping terminal releases.
    pub(crate) fn retain_terminal(&mut self) {
        let mut kept = 0usize;
        for i in 0..self.len {
            let idx = (self.head + i) % CAPACITY;
            if let Some(ev) = self.events[idx].take()
                && matches!(ev.phase, TouchPhase::Up | TouchPhase::Cancel)
            {
                self.events[(self.head + kept) % CAPACITY] = Some(ev);
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// Samples discarded because the buffer was full.
    pub(crate) fn dropped(&self) -> u32 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(pointer_id: u32, phase: TouchPhase) -> TouchEvent {
        TouchEvent {
            pointer_id,
            x: 0.0,
            y: 0.0,
            phase,
            timestamp_us: 0,
        }
    }

    #[test]
    fn overflow_evicts_oldest_move_before_down_or_up() {
        let mut buf = TouchBuffer::new();
        buf.push(ev(0, TouchPhase::Down));
        for i in 1..CAPACITY {
            buf.push(ev(i as u32, TouchPhase::Move));
        }
        buf.push(ev(99, TouchPhase::Up));
        assert_eq!(buf.dropped(), 1);
        let first = buf.pop().unwrap();
        assert_eq!(first.phase, TouchPhase::Down);
        assert_eq!(first.pointer_id, 0);
        let second = buf.pop().unwrap();
        assert_eq!(second.phase, TouchPhase::Move);
        assert_eq!(second.pointer_id, 2);
        let mut last = second;
        while let Some(next) = buf.pop() {
            last = next;
        }
        assert_eq!(last.phase, TouchPhase::Up);
        assert_eq!(last.pointer_id, 99);
    }
}
