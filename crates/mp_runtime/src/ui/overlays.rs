//! Stacked modals, non-blocking toasts and the tutorial spotlight.
//!
//! All fixed-capacity and allocation-free: the modal stack holds at most
//! [`MAX_MODAL_DEPTH`] entries, toasts expire from a small ring-like array,
//! and the spotlight is a single optional target rect.

use mp_ui::UIRect;

use super::widgets::LabelBuf;

/// Maximum simultaneously stacked modals.
pub const MAX_MODAL_DEPTH: usize = 6;
/// Maximum queued toasts.
pub const MAX_TOASTS: usize = 4;

/// One open modal: its widget id plus the pre-order node range of its
/// subtree (end exclusive), used for subtree-only hit-testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalEntry {
    /// Widget.
    pub widget: u16,
    /// Node start.
    pub node_start: u16,
    /// Node end.
    pub node_end: u16,
}

/// LIFO stack of open modals (last opened is on top).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModalStack {
    entries: [Option<ModalEntry>; MAX_MODAL_DEPTH],
    len: usize,
}

impl ModalStack {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            entries: [None; MAX_MODAL_DEPTH],
            len: 0,
        }
    }

    /// Push a modal. Returns false when the stack is full.
    pub fn push(&mut self, widget: u16, node_start: u16, node_end: u16) -> bool {
        if self.len >= MAX_MODAL_DEPTH {
            return false;
        }
        self.entries[self.len] = Some(ModalEntry {
            widget,
            node_start,
            node_end,
        });
        self.len += 1;
        true
    }

    /// Pop the top modal.
    pub fn pop(&mut self) -> Option<ModalEntry> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        self.entries[self.len].take()
    }

    /// Remove a specific modal wherever it sits in the stack.
    pub fn remove(&mut self, widget: u16) -> bool {
        let Some(index) = self.entries[..self.len]
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.widget == widget))
        else {
            return false;
        };
        for next in index + 1..self.len {
            self.entries[next - 1] = self.entries[next];
        }
        self.entries[self.len - 1] = None;
        self.len -= 1;
        true
    }

    /// Top.
    pub fn top(&self) -> Option<ModalEntry> {
        if self.len == 0 {
            None
        } else {
            self.entries[self.len - 1]
        }
    }

    /// Contains.
    pub fn contains(&self, widget: u16) -> bool {
        self.entries[..self.len]
            .iter()
            .flatten()
            .any(|entry| entry.widget == widget)
    }

    /// Set end.
    pub fn set_end(&mut self, widget: u16, node_end: u16) {
        if let Some(entry) = self.entries[..self.len]
            .iter_mut()
            .flatten()
            .find(|entry| entry.widget == widget)
        {
            entry.node_end = node_end;
        }
    }

    /// Record the subtree end of the top entry (called by the hit rebuild
    /// once the modal subtree has been walked).
    pub fn set_top_end(&mut self, node_end: u16) {
        if let Some(entry) = self.top_mut() {
            entry.node_end = node_end;
        }
    }

    fn top_mut(&mut self) -> Option<&mut ModalEntry> {
        if self.len == 0 {
            None
        } else {
            self.entries[self.len - 1].as_mut()
        }
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.entries = [None; MAX_MODAL_DEPTH];
        self.len = 0;
    }
}

/// One transient banner message.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Toast {
    /// Text.
    pub text: LabelBuf,
    /// Ttl.
    pub ttl: f32,
}

/// Fixed-capacity queue of non-blocking toast banners (render-only; never
/// hittable, so gameplay touches always fall through).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToastQueue {
    toasts: [Toast; MAX_TOASTS],
    len: usize,
}

impl ToastQueue {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            toasts: [Toast::default(); MAX_TOASTS],
            len: 0,
        }
    }

    /// Queue a toast for `ttl_secs`. Returns false when full.
    pub fn push(&mut self, text: &str, ttl_secs: f32) -> bool {
        if self.len >= MAX_TOASTS {
            return false;
        }
        let mut toast = Toast::default();
        toast.text.set(text);
        toast.ttl = ttl_secs.max(0.0);
        self.toasts[self.len] = toast;
        self.len += 1;
        true
    }

    /// Age every toast; expired ones drop out, order preserved.
    pub fn update(&mut self, dt: f32) {
        let mut write = 0usize;
        for read in 0..self.len {
            let mut toast = self.toasts[read];
            toast.ttl -= dt.max(0.0);
            if toast.ttl > 0.0 {
                self.toasts[write] = toast;
                write += 1;
            }
        }
        for slot in &mut self.toasts[write..self.len] {
            *slot = Toast::default();
        }
        self.len = write;
    }

    /// Get.
    pub fn get(&self, index: usize) -> Option<&Toast> {
        self.toasts[..self.len].get(index)
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.toasts = [Toast::default(); MAX_TOASTS];
        self.len = 0;
    }
}

/// Tutorial spotlight: taps outside `target` are eaten, taps inside pass
/// through to the game/widget underneath.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spotlight {
    target: Option<UIRect>,
}

impl Spotlight {
    /// Create a new instance.
    pub fn new() -> Self {
        Self { target: None }
    }

    /// Set.
    pub fn set(&mut self, target: UIRect) {
        self.target = Some(target);
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.target = None;
    }

    /// Active.
    pub fn active(&self) -> bool {
        self.target.is_some()
    }

    /// Target.
    pub fn target(&self) -> Option<UIRect> {
        self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_stack_is_lifo_with_capacity() {
        let mut stack = ModalStack::new();
        assert!(stack.push(1, 10, 12));
        assert!(stack.push(2, 20, 25));
        assert_eq!(stack.top().map(|e| e.widget), Some(2));
        stack.set_top_end(30);
        assert_eq!(stack.top().map(|e| e.node_end), Some(30));
        assert_eq!(stack.pop().map(|e| e.widget), Some(2));
        assert_eq!(stack.top().map(|e| e.widget), Some(1));
        for i in 0..MAX_MODAL_DEPTH {
            stack.push(i as u16, 0, 1);
        }
        assert!(!stack.push(99, 0, 1), "full stack rejects");
    }

    #[test]
    fn modal_stack_removes_a_middle_entry() {
        let mut stack = ModalStack::new();
        assert!(stack.push(1, 10, 12));
        assert!(stack.push(2, 20, 25));
        assert!(stack.push(3, 30, 35));
        assert!(stack.remove(2));
        assert_eq!(stack.top().map(|e| e.widget), Some(3));
        assert!(stack.contains(1) && !stack.contains(2) && stack.contains(3));
        assert_eq!(stack.len(), 2);
        assert!(!stack.remove(2));
        assert_eq!(stack.pop().map(|e| e.widget), Some(3));
        assert!(stack.remove(1));
        assert!(stack.is_empty());
        assert!(!stack.remove(1));
    }

    #[test]
    fn toasts_expire_in_order() {
        let mut queue = ToastQueue::new();
        assert!(queue.push("one", 1.0));
        assert!(queue.push("two", 5.0));
        queue.update(2.0);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.get(0).map(|t| t.text.as_str()), Some("two"));
        queue.update(10.0);
        assert!(queue.is_empty());
    }

    #[test]
    fn spotlight_set_clear() {
        let mut spot = Spotlight::new();
        assert!(!spot.active());
        spot.set(UIRect {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
        });
        assert!(spot.active());
        spot.clear();
        assert!(!spot.active());
    }
}
