//! Fixed-capacity world-pin table and its screen projection.

use mp_core::StableId;
use mp_render_2d::CameraView;
use mp_ui::{PinAnchor, UIRect, anchored_rect, clamp_rect_inside};

/// Maximum pins registered on one tree.
pub const MAX_PINS: usize = 16;

/// What a pin follows: an entity or a fixed world point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinTarget {
    /// Entity variant.
    Entity(StableId),
    /// Point variant.
    Point([f32; 2]),
}

impl Default for PinTarget {
    fn default() -> Self {
        Self::Point([0.0; 2])
    }
}

/// One anchored HUD node and its last projected placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    /// Node.
    pub node: u16,
    /// Target.
    pub target: PinTarget,
    /// Offset.
    pub offset: [f32; 2],
    /// Anchor.
    pub anchor: PinAnchor,
    /// Whether clamp is enabled.
    pub clamp: bool,
    /// Canvas-space rect origin computed by the last projection.
    pub desired: [f32; 2],
    /// Whether hidden is enabled.
    pub hidden: bool,
}

/// Fixed-capacity pin table.
#[derive(Clone, Debug)]
pub struct PinTable {
    entries: [Option<Pin>; MAX_PINS],
    dropped: u32,
}

impl Default for PinTable {
    fn default() -> Self {
        Self::new()
    }
}

impl PinTable {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            entries: [None; MAX_PINS],
            dropped: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.entries.fill(None);
        self.dropped = 0;
    }
    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.entries.iter().flatten().count()
    }
    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Dropped.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
    /// Get.
    pub fn get(&self, node: u16) -> Option<&Pin> {
        self.entries.iter().flatten().find(|pin| pin.node == node)
    }
    fn pin_mut(&mut self, node: u16) -> Option<&mut Pin> {
        self.entries
            .iter_mut()
            .flatten()
            .find(|pin| pin.node == node)
    }
    fn pin_slot_mut(&mut self, node: u16) -> Option<&mut Option<Pin>> {
        self.entries
            .iter_mut()
            .find(|entry| entry.as_ref().is_some_and(|pin| pin.node == node))
    }

    /// Insert.
    pub fn insert(&mut self, node: u16, target: PinTarget) -> bool {
        if let Some(pin) = self.pin_mut(node) {
            pin.target = target;
            return true;
        }
        let Some(slot) = self.entries.iter_mut().find(|slot| slot.is_none()) else {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        };
        *slot = Some(Pin {
            node,
            target,
            offset: [0.0; 2],
            anchor: PinAnchor::Center,
            clamp: false,
            desired: [0.0; 2],
            hidden: true,
        });
        true
    }

    /// Set offset.
    pub fn set_offset(&mut self, node: u16, offset: [f32; 2]) -> bool {
        if !finite_pair(offset) {
            return false;
        }
        let Some(pin) = self.pin_mut(node) else {
            return false;
        };
        pin.offset = offset;
        true
    }

    /// Set anchor.
    pub fn set_anchor(&mut self, node: u16, anchor: PinAnchor, clamp: bool) -> bool {
        let Some(pin) = self.pin_mut(node) else {
            return false;
        };
        pin.anchor = anchor;
        pin.clamp = clamp;
        true
    }

    /// Remove.
    pub fn remove(&mut self, node: u16) -> bool {
        let Some(slot) = self.pin_slot_mut(node) else {
            return false;
        };
        *slot = None;
        true
    }

    /// Offscreen count.
    pub fn offscreen_count(&self) -> usize {
        self.entries
            .iter()
            .flatten()
            .filter(|pin| pin.hidden)
            .count()
    }
    pub(crate) fn entries_mut(&mut self) -> &mut [Option<Pin>] {
        &mut self.entries
    }
}

pub(super) fn finite_pair(pair: [f32; 2]) -> bool {
    pair.iter().all(|value| value.is_finite())
}
fn changed(pin: &Pin, old_desired: [f32; 2], old_hidden: bool) -> bool {
    pin.desired != old_desired || pin.hidden != old_hidden
}

pub(crate) fn project_pin(
    pin: &mut Pin,
    world: Option<[f32; 2]>,
    raw: UIRect,
    view: CameraView,
    canvas: [f32; 2],
) -> bool {
    let old_desired = pin.desired;
    let old_hidden = pin.hidden;
    let world = match pin.target {
        PinTarget::Entity(_) => world,
        PinTarget::Point(point) => Some(point),
    };
    let world = world.filter(|point| finite_pair(*point)).map(|point| {
        if finite_pair(pin.offset) {
            [point[0] + pin.offset[0], point[1] + pin.offset[1]]
        } else {
            point
        }
    });
    let Some(world) = world.filter(|point| finite_pair(*point)) else {
        pin.hidden = true;
        return changed(pin, old_desired, old_hidden);
    };
    let point = view.world_to_screen(world, canvas);
    if !finite_pair(point) {
        pin.hidden = true;
        return changed(pin, old_desired, old_hidden);
    }
    let rect = anchored_rect(point, [raw.width, raw.height], pin.anchor);
    if pin.clamp {
        let rect = clamp_rect_inside(rect, canvas);
        pin.desired = [rect.x, rect.y];
        pin.hidden = false;
    } else if point[0] < 0.0 || point[0] > canvas[0] || point[1] < 0.0 || point[1] > canvas[1] {
        pin.hidden = true;
    } else {
        pin.desired = [rect.x, rect.y];
        pin.hidden = false;
    }
    changed(pin, old_desired, old_hidden)
}
