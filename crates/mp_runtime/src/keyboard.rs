//! Zero-allocation fixed-capacity keyboard state tracker for gameplay input.

/// Maximum number of simultaneously tracked pressed key codes.
pub const MAX_KEYS: usize = 32;

/// Maximum UTF-8 byte length stored per canonical key code (e.g. `"ArrowRight"`).
pub const MAX_KEY_LEN: usize = 32;

#[derive(Clone, Copy)]
struct KeySlot {
    bytes: [u8; MAX_KEY_LEN],
    len: u8,
    just_pressed: bool,
}

impl KeySlot {
    const EMPTY: Self = Self {
        bytes: [0; MAX_KEY_LEN],
        len: 0,
        just_pressed: false,
    };

    fn as_str(&self) -> &str {
        // SAFETY: only written from valid `&str` slices cut on UTF-8 boundaries.
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    fn set(&mut self, code: &str, just_pressed: bool) {
        let truncated = truncate_utf8(code, MAX_KEY_LEN);
        let raw = truncated.as_bytes();
        self.bytes[..raw.len()].copy_from_slice(raw);
        self.len = raw.len() as u8;
        self.just_pressed = just_pressed;
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Fixed-capacity keyboard state performing zero heap allocations per frame.
#[derive(Clone)]
pub struct KeyboardState {
    slots: [KeySlot; MAX_KEYS],
    count: usize,
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for KeyboardState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KeyboardState")
            .field("count", &self.count)
            .finish()
    }
}

impl KeyboardState {
    /// Create an empty keyboard state.
    pub const fn new() -> Self {
        Self {
            slots: [KeySlot::EMPTY; MAX_KEYS],
            count: 0,
        }
    }

    /// Record a key-down event. Repeated down events preserve `just_pressed = false`.
    pub fn on_key_down(&mut self, code: &str) {
        if code.is_empty() {
            return;
        }
        let code = truncate_utf8(code, MAX_KEY_LEN);
        for slot in &mut self.slots[..self.count] {
            if slot.as_str() == code {
                return;
            }
        }
        if self.count < MAX_KEYS {
            self.slots[self.count].set(code, true);
            self.count += 1;
        }
    }

    /// Record a key-up event, removing the key if present.
    pub fn on_key_up(&mut self, code: &str) {
        let code = truncate_utf8(code, MAX_KEY_LEN);
        if let Some(pos) = self.slots[..self.count]
            .iter()
            .position(|slot| slot.as_str() == code)
        {
            let last = self.count - 1;
            self.slots.swap(pos, last);
            self.slots[last] = KeySlot::EMPTY;
            self.count = last;
        }
    }

    /// Clear all held and just-pressed keys (e.g. on window blur/focus loss).
    pub fn clear(&mut self) {
        for slot in &mut self.slots[..self.count] {
            *slot = KeySlot::EMPTY;
        }
        self.count = 0;
    }

    /// Clear the edge-triggered `just_pressed` flags at the end of a tick.
    pub fn end_tick(&mut self) {
        for slot in &mut self.slots[..self.count] {
            slot.just_pressed = false;
        }
    }

    /// Return `true` while `code` is currently held down.
    pub fn is_key_down(&self, code: &str) -> bool {
        let code = truncate_utf8(code, MAX_KEY_LEN);
        self.slots[..self.count]
            .iter()
            .any(|slot| slot.as_str() == code)
    }

    /// Return `true` if `code` was pressed during the current tick.
    pub fn is_key_just_pressed(&self, code: &str) -> bool {
        let code = truncate_utf8(code, MAX_KEY_LEN);
        self.slots[..self.count]
            .iter()
            .any(|slot| slot.as_str() == code && slot.just_pressed)
    }

    /// Iterate over all currently pressed key codes.
    pub fn keys_pressed(&self) -> impl Iterator<Item = &str> {
        self.slots[..self.count].iter().map(KeySlot::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_down_up_just_pressed_and_clear() {
        let mut kb = KeyboardState::new();
        assert!(!kb.is_key_down("Space"));
        kb.on_key_down("Space");
        assert!(kb.is_key_down("Space"));
        assert!(kb.is_key_just_pressed("Space"));
        kb.end_tick();
        assert!(kb.is_key_down("Space"));
        assert!(!kb.is_key_just_pressed("Space"));
        kb.on_key_down("Space");
        assert!(!kb.is_key_just_pressed("Space"));
        kb.on_key_down("KeyW");
        assert_eq!(kb.keys_pressed().count(), 2);
        kb.on_key_up("Space");
        assert!(!kb.is_key_down("Space"));
        assert!(kb.is_key_down("KeyW"));
        kb.clear();
        assert_eq!(kb.keys_pressed().count(), 0);
    }
}
