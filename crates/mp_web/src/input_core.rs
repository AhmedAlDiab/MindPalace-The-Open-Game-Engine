//! Portable pointer queue and resize-safe coordinate mapping for the browser host.

use std::collections::{BTreeMap, VecDeque};

pub(crate) const MAX_PENDING: usize = 256;

/// Pointer transition phase shared across native unit tests and wasm DOM listeners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

impl PointerPhase {
    fn is_terminal(self) -> bool {
        matches!(self, Self::Up | Self::Cancel)
    }
}

#[path = "input_viewport.rs"]
mod viewport;

pub(crate) use viewport::CanvasMapping;
#[cfg(target_arch = "wasm32")]
pub(crate) use viewport::ViewportBox;
#[cfg(test)]
pub(crate) use viewport::fit_viewport_box;

/// Raw pointer event captured together with its backing-store dimensions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawPointer {
    pub pointer_id: u32,
    pub phase: PointerPhase,
    pub physical: [f32; 2],
    pub backing_size: [u32; 2],
    pub timestamp_us: u64,
    pub is_primary: bool,
}

/// Mapped touch sample emitted to the runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MappedTouch {
    pub pointer_id: u32,
    pub x: f32,
    pub y: f32,
    pub phase: PointerPhase,
    pub timestamp_us: u64,
}

/// Pending hover-cursor update for the browser host.
#[derive(Clone, Copy, Debug)]
enum CursorUpdate {
    Moved {
        physical: [f32; 2],
        backing_size: [u32; 2],
    },
    Cleared,
}

/// Bounded pending pointer queue that never evicts active `Up`/`Cancel` releases.
#[derive(Default)]
pub(crate) struct PointerQueue {
    pending: VecDeque<RawPointer>,
    active: BTreeMap<u32, RawPointer>,
    dom_to_logical: BTreeMap<u32, u32>,
    cursor: Option<CursorUpdate>,
}

impl PointerQueue {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn normalize_id(&mut self, dom_id: u32, is_primary: bool, allocate: bool) -> u32 {
        if let Some(&logical) = self.dom_to_logical.get(&dom_id) {
            return logical;
        }
        if !allocate {
            return if is_primary { 0 } else { dom_id };
        }
        let primary_taken = self.dom_to_logical.values().any(|&id| id == 0);
        let logical = if is_primary && !primary_taken {
            0
        } else {
            let mut candidate = 1u32;
            while self.dom_to_logical.values().any(|&id| id == candidate) {
                candidate = candidate.saturating_add(1);
            }
            candidate
        };
        self.dom_to_logical.insert(dom_id, logical);
        logical
    }

    pub(crate) fn pointer_down(&mut self, mut raw: RawPointer) {
        if self.pending.len() >= MAX_PENDING && !self.evict_non_terminal() {
            // Do not evict terminal releases or strand an active pointer id.
            return;
        }
        let dom_id = raw.pointer_id;
        raw.pointer_id = self.normalize_id(dom_id, raw.is_primary, true);
        self.active.insert(raw.pointer_id, raw);
        self.pending.push_back(raw);
    }

    pub(crate) fn pointer_move(&mut self, mut raw: RawPointer) {
        if raw.is_primary {
            self.cursor = Some(CursorUpdate::Moved {
                physical: raw.physical,
                backing_size: raw.backing_size,
            });
        }
        let logical_id = self.normalize_id(raw.pointer_id, raw.is_primary, false);
        if !self.active.contains_key(&logical_id) {
            return;
        }
        raw.pointer_id = logical_id;
        self.active.insert(raw.pointer_id, raw);
        for item in self.pending.iter_mut().rev() {
            if item.pointer_id == raw.pointer_id {
                if item.phase == PointerPhase::Move {
                    item.physical = raw.physical;
                    item.backing_size = raw.backing_size;
                    item.timestamp_us = raw.timestamp_us;
                    return;
                }
                break;
            }
        }
        if self.pending.len() >= MAX_PENDING {
            let Some(pos) = self
                .pending
                .iter()
                .position(|item| item.phase == PointerPhase::Move)
            else {
                return;
            };
            self.pending.remove(pos);
        }
        self.pending.push_back(raw);
    }

    pub(crate) fn pointer_up(&mut self, mut raw: RawPointer) {
        let dom_id = raw.pointer_id;
        let logical_id = self.dom_to_logical.remove(&dom_id).unwrap_or(dom_id);
        if self.active.remove(&logical_id).is_some() {
            raw.pointer_id = logical_id;
            self.push_terminal(raw);
        }
    }

    pub(crate) fn pointer_cancel(&mut self, mut raw: RawPointer) {
        let dom_id = raw.pointer_id;
        let logical_id = self.dom_to_logical.remove(&dom_id).unwrap_or(dom_id);
        if self.active.remove(&logical_id).is_some() {
            raw.pointer_id = logical_id;
            self.push_terminal(raw);
        }
    }

    pub(crate) fn cursor_leave(&mut self) {
        self.cursor = Some(CursorUpdate::Cleared);
    }

    pub(crate) fn take_cursor(&mut self, mapping: &CanvasMapping) -> Option<Option<[f32; 2]>> {
        match self.cursor.take()? {
            CursorUpdate::Moved {
                physical,
                backing_size,
            } => mapping.map_for_backing(backing_size, physical).map(Some),
            CursorUpdate::Cleared => Some(None),
        }
    }

    /// Emit a terminal `Cancel` for every currently active pointer (e.g. on blur).
    pub(crate) fn cancel_all(&mut self) {
        self.dom_to_logical.clear();
        self.cursor = Some(CursorUpdate::Cleared);
        let active = std::mem::take(&mut self.active);
        for (_, mut last) in active {
            last.phase = PointerPhase::Cancel;
            self.push_terminal(last);
        }
    }

    fn push_terminal(&mut self, raw: RawPointer) {
        if self.pending.len() >= MAX_PENDING {
            let _ = self.evict_non_terminal();
        }
        self.pending.push_back(raw);
    }

    fn evict_non_terminal(&mut self) -> bool {
        if let Some(pos) = self
            .pending
            .iter()
            .position(|item| item.phase == PointerPhase::Move)
            .or_else(|| {
                self.pending
                    .iter()
                    .position(|item| !item.phase.is_terminal())
            })
        {
            self.pending.remove(pos);
            return true;
        }
        false
    }

    pub(crate) fn drain_mapped(&mut self, mapping: &CanvasMapping) -> Vec<MappedTouch> {
        let mut touches = Vec::with_capacity(self.pending.len());
        for raw in self.pending.drain(..) {
            if let Some([x, y]) = mapping.map_for_backing(raw.backing_size, raw.physical) {
                touches.push(MappedTouch {
                    pointer_id: raw.pointer_id,
                    x,
                    y,
                    phase: raw.phase,
                    timestamp_us: raw.timestamp_us,
                });
            }
        }
        touches
    }
}

#[cfg(test)]
#[path = "input_core_tests.rs"]
mod tests;
