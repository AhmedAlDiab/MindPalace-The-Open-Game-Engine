//! Zero-allocation fixed-capacity keyboard state tracker for gameplay input.

/// Maximum number of simultaneously tracked pressed key codes.
pub const MAX_KEYS: usize = 32;

/// Maximum number of per-tick key transition events buffered without allocation.
pub const MAX_KEY_EVENTS: usize = 64;

/// Maximum UTF-8 byte length stored per canonical key code (e.g. `"ArrowRight"`).
pub const MAX_KEY_LEN: usize = 32;

/// One discrete keyboard transition recorded during the current frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    bytes: [u8; MAX_KEY_LEN],
    len: u8,
    /// `true` for key-down transitions, `false` for key-up transitions.
    pub pressed: bool,
}

impl KeyEvent {
    const EMPTY: Self = Self {
        bytes: [0; MAX_KEY_LEN],
        len: 0,
        pressed: false,
    };

    /// Create a key event with `code` truncated on a UTF-8 boundary to `MAX_KEY_LEN`.
    pub fn new(code: &str, pressed: bool) -> Self {
        let truncated = truncate_utf8(code, MAX_KEY_LEN);
        let raw = truncated.as_bytes();
        let mut bytes = [0u8; MAX_KEY_LEN];
        bytes[..raw.len()].copy_from_slice(raw);
        Self {
            bytes,
            len: raw.len() as u8,
            pressed,
        }
    }

    /// Borrow the canonical key code string.
    pub fn code(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
struct KeySlot {
    bytes: [u8; MAX_KEY_LEN],
    len: u8,
    just_pressed: bool,
    pending_release: bool,
}

impl KeySlot {
    const EMPTY: Self = Self {
        bytes: [0; MAX_KEY_LEN],
        len: 0,
        just_pressed: false,
        pending_release: false,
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
        self.pending_release = false;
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
    events: [KeyEvent; MAX_KEY_EVENTS],
    event_count: usize,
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
            events: [KeyEvent::EMPTY; MAX_KEY_EVENTS],
            event_count: 0,
        }
    }

    fn push_event(&mut self, code: &str, pressed: bool) {
        if self.event_count < MAX_KEY_EVENTS {
            self.events[self.event_count] = KeyEvent::new(code, pressed);
            self.event_count += 1;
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
                slot.pending_release = false;
                return;
            }
        }
        if self.count < MAX_KEYS {
            self.slots[self.count].set(code, true);
            self.count += 1;
        }
        self.push_event(code, true);
    }

    /// Record a key-up event. Sub-tick releases on a `just_pressed` key stay
    /// readable until [`Self::end_tick`] removes the slot.
    pub fn on_key_up(&mut self, code: &str) {
        let code = truncate_utf8(code, MAX_KEY_LEN);
        if let Some(pos) = self.slots[..self.count]
            .iter()
            .position(|slot| slot.as_str() == code)
        {
            self.push_event(code, false);
            if self.slots[pos].just_pressed {
                self.slots[pos].pending_release = true;
            } else {
                let last = self.count - 1;
                self.slots.swap(pos, last);
                self.slots[last] = KeySlot::EMPTY;
                self.count = last;
            }
        }
    }

    /// Clear all held and just-pressed keys (e.g. on window blur/focus loss).
    pub fn clear(&mut self) {
        for slot in &mut self.slots[..self.count] {
            *slot = KeySlot::EMPTY;
        }
        self.count = 0;
        self.event_count = 0;
    }

    /// Clear edge-triggered `just_pressed` flags and remove keys released sub-tick.
    pub fn end_tick(&mut self) {
        let mut i = 0;
        while i < self.count {
            if self.slots[i].pending_release {
                let last = self.count - 1;
                self.slots.swap(i, last);
                self.slots[last] = KeySlot::EMPTY;
                self.count = last;
            } else {
                self.slots[i].just_pressed = false;
                i += 1;
            }
        }
        self.event_count = 0;
    }

    /// Slice of discrete key transitions recorded during the current frame.
    pub fn key_events(&self) -> &[KeyEvent] {
        &self.events[..self.event_count]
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

    /// Iterate over key codes pressed during the current tick.
    pub fn keys_just_pressed(&self) -> impl Iterator<Item = &str> {
        self.slots[..self.count]
            .iter()
            .filter(|slot| slot.just_pressed)
            .map(KeySlot::as_str)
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

    #[test]
    fn sub_tick_tap_stays_readable_until_end_tick() {
        let mut kb = KeyboardState::new();
        kb.on_key_down("Space");
        kb.on_key_up("Space");
        assert!(kb.is_key_down("Space"));
        assert!(kb.is_key_just_pressed("Space"));
        assert_eq!(kb.keys_pressed().count(), 1);
        kb.end_tick();
        assert!(!kb.is_key_down("Space"));
        assert!(!kb.is_key_just_pressed("Space"));
        assert_eq!(kb.keys_pressed().count(), 0);
    }

    #[test]
    fn sub_tick_repress_remains_held_after_end_tick() {
        let mut kb = KeyboardState::new();
        kb.on_key_down("KeyJ");
        kb.on_key_up("KeyJ");
        kb.on_key_down("KeyJ");
        assert!(kb.is_key_down("KeyJ"));
        assert!(kb.is_key_just_pressed("KeyJ"));
        kb.end_tick();
        assert!(kb.is_key_down("KeyJ"));
        assert!(!kb.is_key_just_pressed("KeyJ"));
    }

    #[test]
    fn multiple_sub_tick_taps_mixed_with_held_keys() {
        let mut kb = KeyboardState::new();
        kb.on_key_down("KeyW");
        kb.end_tick();
        kb.on_key_down("KeyA");
        kb.on_key_down("Space");
        kb.on_key_down("KeyD");
        kb.on_key_up("KeyA");
        kb.on_key_up("KeyD");
        kb.on_key_up("KeyW");
        assert!(!kb.is_key_down("KeyW"));
        assert!(kb.is_key_down("KeyA"));
        assert!(kb.is_key_down("Space"));
        assert!(kb.is_key_down("KeyD"));
        kb.end_tick();
        assert!(!kb.is_key_down("KeyA"));
        assert!(!kb.is_key_down("KeyD"));
        assert!(kb.is_key_down("Space"));
        assert_eq!(kb.keys_pressed().collect::<Vec<_>>(), vec!["Space"]);
    }

    #[test]
    fn key_events_record_down_and_up_transitions_in_order() {
        let mut kb = KeyboardState::new();
        kb.on_key_down("ArrowLeft");
        kb.on_key_up("ArrowLeft");
        assert!(kb.is_key_just_pressed("ArrowLeft"));
        assert_eq!(kb.key_events().len(), 2);
        assert_eq!(kb.key_events()[0].code(), "ArrowLeft");
        assert!(kb.key_events()[0].pressed);
        assert_eq!(kb.key_events()[1].code(), "ArrowLeft");
        assert!(!kb.key_events()[1].pressed);
        kb.end_tick();
        assert!(!kb.is_key_just_pressed("ArrowLeft"));
        assert!(kb.key_events().is_empty());
    }
}
