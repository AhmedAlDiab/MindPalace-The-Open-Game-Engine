//! Zero-allocation unified action mapping across keyboard, gamepad, and pointer input.

use crate::GameApp;
#[path = "action_binding.rs"]
mod binding;
pub use binding::InputBinding;
use binding::{sample_binding, truncate_utf8};

/// Maximum number of distinct logical actions stored in an [`ActionMap`].
pub const MAX_ACTIONS: usize = 32;

/// Maximum number of [`InputBinding`]s attached to a single action.
pub const MAX_BINDINGS_PER_ACTION: usize = 4;

/// Maximum UTF-8 byte length stored for action names and owned key codes.
pub const MAX_ACTION_NAME_BYTES: usize = 24;

#[derive(Clone, Copy)]
struct ActionSlot {
    name: [u8; MAX_ACTION_NAME_BYTES],
    name_len: u8,
    bindings: [Option<InputBinding>; MAX_BINDINGS_PER_ACTION],
    binding_len: u8,
    pressed: bool,
    just_pressed: bool,
    last_pressed_tick: Option<u64>,
}

impl ActionSlot {
    const EMPTY: Self = Self {
        name: [0u8; MAX_ACTION_NAME_BYTES],
        name_len: 0,
        bindings: [None; MAX_BINDINGS_PER_ACTION],
        binding_len: 0,
        pressed: false,
        just_pressed: false,
        last_pressed_tick: None,
    };

    fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }

    fn set_name(&mut self, name: &str) {
        let end = truncate_utf8(name, MAX_ACTION_NAME_BYTES);
        self.name = [0u8; MAX_ACTION_NAME_BYTES];
        self.name[..end].copy_from_slice(&name.as_bytes()[..end]);
        self.name_len = end as u8;
    }
}

/// Fixed-capacity action map with input buffering and conflict detection (`0` heap allocs).
#[derive(Clone)]
pub struct ActionMap {
    slots: [ActionSlot; MAX_ACTIONS],
    count: usize,
    last_tick: u64,
}

impl Default for ActionMap {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for ActionMap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ActionMap")
            .field("count", &self.count)
            .field("last_tick", &self.last_tick)
            .finish()
    }
}

impl ActionMap {
    /// Create an empty action map.
    pub const fn new() -> Self {
        Self {
            slots: [ActionSlot::EMPTY; MAX_ACTIONS],
            count: 0,
            last_tick: 0,
        }
    }

    /// Attach `binding` to `action`, creating the action slot if needed.
    /// Returns `false` if `action` is empty or the map/slot capacity is full.
    pub fn bind(&mut self, action: &str, binding: InputBinding) -> bool {
        if action.is_empty() {
            return false;
        }
        let idx = if let Some(i) = self.find_index(action) {
            i
        } else {
            if self.count >= MAX_ACTIONS {
                return false;
            }
            let i = self.count;
            self.slots[i] = ActionSlot::EMPTY;
            self.slots[i].set_name(action);
            self.count += 1;
            i
        };
        let slot = &mut self.slots[idx];
        for b in slot.bindings[..slot.binding_len as usize].iter().flatten() {
            if b == &binding {
                return true;
            }
        }
        if (slot.binding_len as usize) >= MAX_BINDINGS_PER_ACTION {
            return false;
        }
        slot.bindings[slot.binding_len as usize] = Some(binding);
        slot.binding_len += 1;
        true
    }

    /// Remove all bindings and state for `action`.
    pub fn unbind_action(&mut self, action: &str) {
        if let Some(pos) = self.find_index(action) {
            let last = self.count - 1;
            self.slots.swap(pos, last);
            self.slots[last] = ActionSlot::EMPTY;
            self.count = last;
        }
    }

    /// Replace all bindings on `action` with `bindings`.
    pub fn rebind(&mut self, action: &str, bindings: &[InputBinding]) -> bool {
        if action.is_empty() || bindings.len() > MAX_BINDINGS_PER_ACTION {
            return false;
        }
        self.unbind_action(action);
        let mut ok = true;
        for &b in bindings {
            ok &= self.bind(action, b);
        }
        ok
    }

    /// Write pairs of distinct action names sharing a conflicting binding into `out`.
    pub fn conflicts_into<'a>(&'a self, out: &mut [(&'a str, &'a str)]) -> usize {
        let mut written = 0usize;
        for i in 0..self.count {
            for j in (i + 1)..self.count {
                let a = &self.slots[i];
                let b = &self.slots[j];
                let dup = a.bindings[..a.binding_len as usize]
                    .iter()
                    .flatten()
                    .any(|ba| {
                        b.bindings[..b.binding_len as usize]
                            .iter()
                            .flatten()
                            .any(|bb| ba.conflicts_with(bb))
                    });
                if dup && written < out.len() {
                    out[written] = (a.name_str(), b.name_str());
                    written += 1;
                }
            }
        }
        written
    }

    /// Sample current keyboard, gamepad, and pointer state from `app` (`0` heap allocs).
    pub fn update(&mut self, app: &GameApp) {
        let tick = app.tick();
        self.last_tick = tick;
        for slot in &mut self.slots[..self.count] {
            let was_pressed = slot.pressed;
            let mut down = false;
            let mut edge = false;
            for binding in slot.bindings[..slot.binding_len as usize].iter().flatten() {
                let (b_down, b_edge) = sample_binding(app, binding);
                down |= b_down;
                edge |= b_edge;
            }
            slot.pressed = down;
            slot.just_pressed = edge || (down && !was_pressed);
            if slot.just_pressed {
                slot.last_pressed_tick = Some(tick);
            }
        }
    }

    /// Return `true` while any binding for `action` is active.
    pub fn is_pressed(&self, action: &str) -> bool {
        self.find_index(action)
            .is_some_and(|i| self.slots[i].pressed)
    }

    /// Return `true` if `action` transitioned to pressed on the most recent [`Self::update`].
    pub fn is_just_pressed(&self, action: &str) -> bool {
        self.find_index(action)
            .is_some_and(|i| self.slots[i].just_pressed)
    }

    /// Return `true` if `action` was just-pressed within the last `window_ticks` ticks.
    pub fn buffered_just_pressed(&self, action: &str, window_ticks: u32) -> bool {
        let Some(idx) = self.find_index(action) else {
            return false;
        };
        let Some(stamp) = self.slots[idx].last_pressed_tick else {
            return false;
        };
        self.last_tick.saturating_sub(stamp) <= u64::from(window_ticks)
    }

    /// Combine two opposing actions into a signed axis in `{-1.0, 0.0, 1.0}`.
    pub fn axis(&self, neg_action: &str, pos_action: &str) -> f32 {
        let neg = if self.is_pressed(neg_action) {
            1.0
        } else {
            0.0
        };
        let pos = if self.is_pressed(pos_action) {
            1.0
        } else {
            0.0
        };
        pos - neg
    }

    fn find_index(&self, action: &str) -> Option<usize> {
        let end = truncate_utf8(action, MAX_ACTION_NAME_BYTES);
        let key = &action[..end];
        self.slots[..self.count]
            .iter()
            .position(|slot| slot.name_str() == key)
    }
}

#[cfg(test)]
#[path = "action_map_tests.rs"]
mod tests;
