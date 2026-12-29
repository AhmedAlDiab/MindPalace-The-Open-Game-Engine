//! Portable keyboard event queue for the browser host.
//!
//! Keeps `keydown`, `keyup`, and window `blur` ordering testable on native
//! targets without requiring `wasm32-unknown-unknown` or DOM handles.

use std::collections::VecDeque;

/// Maximum number of queued keyboard actions before older events are dropped.
pub(crate) const MAX_PENDING_KEYS: usize = 256;

/// Canonical keyboard or focus-loss action forwarded to `GameApp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeyAction {
    /// A key was pressed (`KeyboardEvent.code`).
    Down(String),
    /// A key was released (`KeyboardEvent.code`).
    Up(String),
    /// The window or canvas lost focus; clear all held keys.
    Blur,
}

/// Bounded FIFO queue of pending keyboard and blur actions.
#[derive(Default, Debug)]
pub(crate) struct KeyQueue {
    pending: VecDeque<KeyAction>,
}

impl KeyQueue {
    /// Create an empty keyboard queue.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Queue a key-down event. Empty codes are ignored.
    pub(crate) fn push_down(&mut self, code: &str) {
        if code.is_empty() {
            return;
        }
        self.push_bounded(KeyAction::Down(code.to_owned()));
    }

    /// Queue a key-up event. Empty codes are ignored.
    pub(crate) fn push_up(&mut self, code: &str) {
        if code.is_empty() {
            return;
        }
        self.push_bounded(KeyAction::Up(code.to_owned()));
    }

    /// Clear pending key events and enqueue [`KeyAction::Blur`] so focus loss
    /// never leaves stuck keys.
    pub(crate) fn push_blur(&mut self) {
        self.pending.clear();
        self.pending.push_back(KeyAction::Blur);
    }

    /// Drain all queued actions in FIFO order.
    pub(crate) fn drain(&mut self) -> Vec<KeyAction> {
        self.pending.drain(..).collect()
    }

    fn push_bounded(&mut self, action: KeyAction) {
        if self.pending.len() >= MAX_PENDING_KEYS {
            let _ = self.pending.pop_front();
        }
        self.pending.push_back(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_queue_preserves_order_and_ignores_empty_codes() {
        let mut q = KeyQueue::new();
        q.push_down("");
        q.push_up("");
        q.push_down("KeyW");
        q.push_down("Space");
        q.push_up("KeyW");
        assert_eq!(
            q.drain(),
            vec![
                KeyAction::Down("KeyW".to_owned()),
                KeyAction::Down("Space".to_owned()),
                KeyAction::Up("KeyW".to_owned()),
            ]
        );
        assert!(q.drain().is_empty());
    }

    #[test]
    fn blur_clears_pending_events_and_prevents_stuck_keys() {
        let mut q = KeyQueue::new();
        q.push_down("ArrowRight");
        q.push_down("KeyA");
        q.push_blur();
        assert_eq!(q.drain(), vec![KeyAction::Blur]);
    }

    #[test]
    fn queue_is_bounded_and_drops_oldest_events() {
        let mut q = KeyQueue::new();
        for i in 0..(MAX_PENDING_KEYS + 5) {
            q.push_down(&format!("K{i}"));
        }
        let drained = q.drain();
        assert_eq!(drained.len(), MAX_PENDING_KEYS);
        assert_eq!(drained.first(), Some(&KeyAction::Down("K5".to_owned())));
        assert_eq!(
            drained.last(),
            Some(&KeyAction::Down(format!("K{}", MAX_PENDING_KEYS + 4)))
        );
    }
}
