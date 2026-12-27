//! World-anchored UI pins: tree bindings and projection overrides.

use mp_core::StableId;
use mp_render_2d::CameraView;
use mp_ui::{PinAnchor, UIRect};

pub(crate) use super::pin_table::PinTable;
use super::pin_table::{PinTarget, finite_pair, project_pin};
use super::tree::UiTree;
use crate::GameApp;

pub(crate) fn pin_override(pins: &PinTable, node: u16, raw: UIRect) -> Option<[f32; 2]> {
    let pin = pins.get(node).filter(|pin| !pin.hidden)?;
    Some([pin.desired[0] - raw.x, pin.desired[1] - raw.y])
}

impl UiTree {
    /// Pins.
    pub fn pins(&self) -> &PinTable {
        &self.pins
    }

    fn insert_pin(&mut self, name: &str, target: PinTarget, offset: Option<[f32; 2]>) -> bool {
        let Some(node) = self.node_by_name(name) else {
            return false;
        };
        if !self.pins.insert(node, target) {
            return false;
        }
        if let Some(offset) = offset {
            self.pins.set_offset(node, offset);
        }
        self.rebuild_hit();
        true
    }

    /// Set pin entity.
    pub fn set_pin_entity(&mut self, name: &str, entity: StableId, offset: [f32; 2]) -> bool {
        finite_pair(offset) && self.insert_pin(name, PinTarget::Entity(entity), Some(offset))
    }

    /// Set pin point.
    pub fn set_pin_point(&mut self, name: &str, world: [f32; 2]) -> bool {
        finite_pair(world) && self.insert_pin(name, PinTarget::Point(world), None)
    }

    /// Set pin offset.
    pub fn set_pin_offset(&mut self, name: &str, offset: [f32; 2]) -> bool {
        if !finite_pair(offset) {
            return false;
        }
        let Some(node) = self.node_by_name(name) else {
            return false;
        };
        self.pins.set_offset(node, offset)
    }

    /// Set pin anchor.
    pub fn set_pin_anchor(&mut self, name: &str, anchor: PinAnchor, clamp: bool) -> bool {
        let Some(node) = self.node_by_name(name) else {
            return false;
        };
        self.pins.set_anchor(node, anchor, clamp)
    }

    /// Clear pin.
    pub fn clear_pin(&mut self, name: &str) -> bool {
        let Some(node) = self.node_by_name(name) else {
            return false;
        };
        if !self.pins.remove(node) {
            return false;
        }
        self.rebuild_hit();
        true
    }

    /// Clear pins.
    pub fn clear_pins(&mut self) {
        self.pins.clear();
        self.rebuild_hit();
    }

    /// Update world pins.
    pub fn update_world_pins(&mut self, app: &GameApp) {
        let (w, h) = app.canvas_size();
        let canvas = [w as f32, h as f32];
        let view = app.camera_rig().unshaken_view(canvas);
        let mut changed = false;
        let layout = &self.layout;
        for entry in self.pins.entries_mut() {
            let Some(pin) = entry.as_mut() else { continue };
            let world = match pin.target {
                PinTarget::Entity(id) => app.world_transform(id).map(|t| [t.x, t.y]),
                PinTarget::Point(_) => None,
            };
            let raw = layout.get(pin.node as usize).unwrap_or_default();
            changed |= project_pin(pin, world, raw, view, canvas);
        }
        if changed {
            self.rebuild_hit();
        }
    }

    /// Update pins for view.
    pub fn update_pins_for_view(&mut self, view: CameraView, canvas: [f32; 2]) {
        let mut changed = false;
        let layout = &self.layout;
        for entry in self.pins.entries_mut() {
            let Some(pin) = entry.as_mut() else { continue };
            if matches!(pin.target, PinTarget::Entity(_)) {
                continue;
            }
            let raw = layout.get(pin.node as usize).unwrap_or_default();
            changed |= project_pin(pin, None, raw, view, canvas);
        }
        if changed {
            self.rebuild_hit();
        }
    }

    pub(crate) fn pin_override(&self, node: u16, raw: UIRect) -> Option<[f32; 2]> {
        pin_override(&self.pins, node, raw)
    }

    pub(crate) fn pin_hidden(&self, node: u16) -> bool {
        self.pins.get(node).is_some_and(|pin| pin.hidden)
    }
}
