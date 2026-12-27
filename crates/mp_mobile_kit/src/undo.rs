//! Fixed-capacity undo/redo ring stack with oldest-entry overwrite.

/// Zero-allocation bounded undo/redo stack holding up to `N` snapshots.
#[derive(Clone, Copy, Debug)]
pub struct UndoStack<S: Copy, const N: usize> {
    slots: [Option<S>; N],
    head: usize,
    len: usize,
    /// Number of valid redo states after `cursor`.
    cursor: usize,
}

impl<S: Copy, const N: usize> Default for UndoStack<S, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Copy, const N: usize> UndoStack<S, N> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            slots: [None; N],
            head: 0,
            len: 0,
            cursor: 0,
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

    /// Can undo.
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    /// Can redo.
    pub fn can_redo(&self) -> bool {
        self.cursor < self.len
    }

    /// Push a new state, truncating any redo branch and overwriting oldest when full.
    pub fn push(&mut self, state: S) {
        if N == 0 {
            return;
        }
        // Drop redo tail if user pushed after undoing.
        self.len = self.cursor;
        if self.len < N {
            let idx = (self.head + self.len) % N;
            self.slots[idx] = Some(state);
            self.len += 1;
            self.cursor = self.len;
        } else {
            self.slots[self.head] = Some(state);
            self.head = (self.head + 1) % N;
            self.cursor = N;
        }
    }

    /// Pop the most recent undo state and move cursor back by one.
    pub fn undo(&mut self) -> Option<S> {
        if self.cursor == 0 || N == 0 {
            return None;
        }
        self.cursor -= 1;
        let idx = (self.head + self.cursor) % N;
        self.slots[idx]
    }

    /// Step forward into the redo branch and return that state.
    pub fn redo(&mut self) -> Option<S> {
        if self.cursor >= self.len || N == 0 {
            return None;
        }
        let idx = (self.head + self.cursor) % N;
        self.cursor += 1;
        self.slots[idx]
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.slots = [None; N];
        self.head = 0;
        self.len = 0;
        self.cursor = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_truncation_and_ring_overwrite() {
        let mut stack: UndoStack<i32, 3> = UndoStack::new();
        stack.push(1);
        stack.push(2);
        stack.push(3);
        stack.push(4);
        assert_eq!(stack.len(), 3);
        assert_eq!(stack.undo(), Some(4));
        assert_eq!(stack.undo(), Some(3));
        assert!(stack.can_redo());
        stack.push(99);
        assert!(!stack.can_redo());
        assert_eq!(stack.undo(), Some(99));
        assert_eq!(stack.undo(), Some(2));
        assert_eq!(stack.undo(), None);
        assert_eq!(stack.redo(), Some(2));
        stack.clear();
        assert!(stack.is_empty());
    }
}
