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

/// Logical viewport rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewportBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Fit a content rectangle with `content_aspect` (width / height) inside `(width, height)`.
pub(crate) fn fit_viewport_box(width: u32, height: u32, content_aspect: f32) -> ViewportBox {
    let width = width as f32;
    let height = height.max(1) as f32;
    let aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let window_aspect = width / height;
    if window_aspect > aspect {
        let content_width = height * aspect;
        ViewportBox {
            x: (width - content_width) * 0.5,
            y: 0.0,
            width: content_width,
            height,
        }
    } else {
        let content_height = width / aspect;
        ViewportBox {
            x: 0.0,
            y: (height - content_height) * 0.5,
            width,
            height: content_height,
        }
    }
}

/// Layout state used to convert canvas physical pixels into logical touches.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CanvasMapping {
    pub physical: [u32; 2],
    pub viewport: ViewportBox,
    pub canvas_size: [f32; 2],
}

impl CanvasMapping {
    pub(crate) fn new(physical: [u32; 2], viewport: ViewportBox, canvas_size: [f32; 2]) -> Self {
        Self {
            physical,
            viewport,
            canvas_size,
        }
    }

    /// Map a canvas-local physical pixel point through the letterboxed viewport.
    pub(crate) fn map_physical(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        map_through_viewport(self.physical, self.viewport, self.canvas_size, x, y)
    }

    /// Map a queued pointer sample using the backing-store dimensions recorded with it.
    pub(crate) fn map_for_backing(
        &self,
        backing_size: [u32; 2],
        physical: [f32; 2],
    ) -> Option<[f32; 2]> {
        if backing_size[0] > 0 && backing_size[1] > 0 && backing_size != self.physical {
            let aspect = self.canvas_size[0] / self.canvas_size[1].max(1.0);
            let recorded_vp = fit_viewport_box(backing_size[0], backing_size[1], aspect);
            return map_through_viewport(
                backing_size,
                recorded_vp,
                self.canvas_size,
                physical[0],
                physical[1],
            );
        }
        self.map_physical(physical[0], physical[1])
    }
}

fn map_through_viewport(
    physical: [u32; 2],
    viewport: ViewportBox,
    canvas_size: [f32; 2],
    x: f32,
    y: f32,
) -> Option<[f32; 2]> {
    if physical[0] == 0
        || physical[1] == 0
        || !x.is_finite()
        || !y.is_finite()
        || !viewport.x.is_finite()
        || !viewport.y.is_finite()
        || !viewport.width.is_finite()
        || !viewport.height.is_finite()
        || viewport.width <= 0.0
        || viewport.height <= 0.0
        || !canvas_size[0].is_finite()
        || !canvas_size[1].is_finite()
        || canvas_size[0] <= 0.0
        || canvas_size[1] <= 0.0
    {
        return None;
    }
    let lx = (x - viewport.x) / viewport.width * canvas_size[0];
    let ly = (y - viewport.y) / viewport.height * canvas_size[1];
    if !lx.is_finite() || !ly.is_finite() {
        return None;
    }
    Some([lx.clamp(0.0, canvas_size[0]), ly.clamp(0.0, canvas_size[1])])
}

/// Raw pointer event captured together with its backing-store dimensions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawPointer {
    pub pointer_id: u32,
    pub phase: PointerPhase,
    pub physical: [f32; 2],
    pub backing_size: [u32; 2],
    pub timestamp_us: u64,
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

/// Bounded pending pointer queue that never evicts active `Up`/`Cancel` releases.
#[derive(Default)]
pub(crate) struct PointerQueue {
    pending: VecDeque<RawPointer>,
    active: BTreeMap<u32, RawPointer>,
}

impl PointerQueue {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn pointer_down(&mut self, raw: RawPointer) {
        if self.pending.len() >= MAX_PENDING && !self.evict_non_terminal() {
            // Do not evict terminal releases or strand an active pointer id.
            return;
        }
        self.active.insert(raw.pointer_id, raw);
        self.pending.push_back(raw);
    }

    pub(crate) fn pointer_move(&mut self, raw: RawPointer) {
        if !self.active.contains_key(&raw.pointer_id) {
            return;
        }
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

    pub(crate) fn pointer_up(&mut self, raw: RawPointer) {
        if self.active.remove(&raw.pointer_id).is_some() {
            self.push_terminal(raw);
        }
    }

    pub(crate) fn pointer_cancel(&mut self, raw: RawPointer) {
        if self.active.remove(&raw.pointer_id).is_some() {
            self.push_terminal(raw);
        }
    }

    /// Emit a terminal `Cancel` for every currently active pointer (e.g. on blur).
    pub(crate) fn cancel_all(&mut self) {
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
