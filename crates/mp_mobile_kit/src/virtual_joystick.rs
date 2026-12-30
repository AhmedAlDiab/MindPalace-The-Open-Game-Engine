//! Zero-allocation virtual joystick and action button cluster for touch input.

use mp_runtime::TouchPhase;

/// Deadzone-remapped virtual thumbstick with optional floating anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualJoystick {
    /// Resting center `[x, y]` of the joystick base.
    pub anchor: [f32; 2],
    /// Current drag position `[x, y]`.
    pub current: [f32; 2],
    /// Maximum deflection radius in logical pixels.
    pub max_radius: f32,
    /// Normalized deadzone threshold in `[0.0, 0.99]`.
    pub deadzone: f32,
    /// When `true`, the anchor snaps to the touch-down position.
    pub floating: bool,
    /// Pointer currently owning this joystick.
    pub active_pointer: Option<u32>,
    /// Screen hit region `[x, y, width, height]` eligible for capture.
    pub active_zone: [f32; 4],
}

impl VirtualJoystick {
    /// Construct a new joystick with finite-guarded `max_radius` and `deadzone`.
    pub fn new(
        anchor: [f32; 2],
        max_radius: f32,
        deadzone: f32,
        floating: bool,
        active_zone: [f32; 4],
    ) -> Self {
        let r = if max_radius.is_finite() && max_radius > 0.0 {
            max_radius
        } else {
            1.0
        };
        let dz = if deadzone.is_finite() {
            deadzone.clamp(0.0, 0.99)
        } else {
            0.0
        };
        Self {
            anchor: [finite_or(anchor[0], 0.0), finite_or(anchor[1], 0.0)],
            current: [finite_or(anchor[0], 0.0), finite_or(anchor[1], 0.0)],
            max_radius: r,
            deadzone: dz,
            floating,
            active_pointer: None,
            active_zone,
        }
    }

    /// Process a single touch sample.
    pub fn handle_touch(&mut self, pointer_id: u32, phase: TouchPhase, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        match phase {
            TouchPhase::Down => {
                if self.active_pointer.is_none() && in_rect(x, y, self.active_zone) {
                    self.active_pointer = Some(pointer_id);
                    if self.floating {
                        self.anchor = [x, y];
                    }
                    self.current = [x, y];
                }
            }
            TouchPhase::Move => {
                if self.active_pointer == Some(pointer_id) {
                    self.current = [x, y];
                }
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                if self.active_pointer == Some(pointer_id) {
                    self.reset();
                }
            }
        }
    }

    /// Deadzone-remapped direction vector in `[-1.0, 1.0]` with length `<= 1.0`.
    pub fn axis(&self) -> [f32; 2] {
        if self.active_pointer.is_none() {
            return [0.0, 0.0];
        }
        let dx = self.current[0] - self.anchor[0];
        let dy = self.current[1] - self.anchor[1];
        let dist = libm::hypotf(dx, dy);
        if !dist.is_finite() || dist <= 1e-6 {
            return [0.0, 0.0];
        }
        let r = if self.max_radius.is_finite() && self.max_radius > 0.0 {
            self.max_radius
        } else {
            1.0
        };
        let norm = (dist / r).clamp(0.0, 1.0);
        if norm <= self.deadzone {
            return [0.0, 0.0];
        }
        let remapped = ((norm - self.deadzone) / (1.0 - self.deadzone)).clamp(0.0, 1.0);
        let inv = remapped / dist;
        [dx * inv, dy * inv]
    }

    /// Remapped deflection magnitude in `[0.0, 1.0]`.
    pub fn magnitude(&self) -> f32 {
        let [ax, ay] = self.axis();
        libm::hypotf(ax, ay).clamp(0.0, 1.0)
    }

    /// Release any active pointer and recenter the thumbstick.
    pub fn reset(&mut self) {
        self.active_pointer = None;
        self.current = self.anchor;
    }
}

/// Circular touch zone for one button in an [`ActionButtonCluster`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionButtonZone {
    /// Center `[x, y]` in logical screen pixels.
    pub center: [f32; 2],
    /// Hit radius in logical screen pixels.
    pub radius: f32,
    /// Pointer currently holding this button.
    pub pointer_id: Option<u32>,
    /// Whether the button is currently pressed.
    pub down: bool,
    /// Whether the button was pressed during the previous tick.
    pub prev_down: bool,
}

impl ActionButtonZone {
    /// Create a circular button zone at `center` with `radius`.
    pub fn new(center: [f32; 2], radius: f32) -> Self {
        Self {
            center: [finite_or(center[0], 0.0), finite_or(center[1], 0.0)],
            radius: if radius.is_finite() && radius > 0.0 {
                radius
            } else {
                0.0
            },
            pointer_id: None,
            down: false,
            prev_down: false,
        }
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let dx = x - self.center[0];
        let dy = y - self.center[1];
        dx * dx + dy * dy <= self.radius * self.radius
    }
}

/// Fixed-capacity cluster of up to 4 circular touch action buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionButtonCluster {
    /// Button slots.
    pub buttons: [ActionButtonZone; 4],
}

impl ActionButtonCluster {
    /// Create a cluster from 4 button zones.
    pub const fn new(buttons: [ActionButtonZone; 4]) -> Self {
        Self { buttons }
    }

    /// Snapshot `prev_down` at the start of a fixed tick.
    pub fn begin_tick(&mut self) {
        for btn in &mut self.buttons {
            btn.prev_down = btn.down;
        }
    }

    /// Process a touch event across all button zones.
    pub fn handle_touch(&mut self, pointer_id: u32, phase: TouchPhase, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        match phase {
            TouchPhase::Down => {
                for btn in &mut self.buttons {
                    if btn.pointer_id.is_none() && btn.contains(x, y) {
                        btn.pointer_id = Some(pointer_id);
                        btn.down = true;
                        break;
                    }
                }
            }
            TouchPhase::Move => {}
            TouchPhase::Up | TouchPhase::Cancel => {
                for btn in &mut self.buttons {
                    if btn.pointer_id == Some(pointer_id) {
                        btn.pointer_id = None;
                        btn.down = false;
                    }
                }
            }
        }
    }

    /// Whether button `idx` is currently held down.
    pub fn is_down(&self, idx: usize) -> bool {
        self.buttons.get(idx).is_some_and(|b| b.down)
    }

    /// Whether button `idx` transitioned from up to down since the last [`Self::begin_tick`].
    pub fn is_just_pressed(&self, idx: usize) -> bool {
        self.buttons
            .get(idx)
            .is_some_and(|b| b.down && !b.prev_down)
    }

    /// Release all button pointers and clear pressed state.
    pub fn reset(&mut self) {
        for btn in &mut self.buttons {
            btn.pointer_id = None;
            btn.down = false;
            btn.prev_down = false;
        }
    }
}

fn in_rect(x: f32, y: f32, rect: [f32; 4]) -> bool {
    x >= rect[0] && y >= rect[1] && x <= rect[0] + rect[2] && y <= rect[1] + rect[3]
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[cfg(test)]
#[path = "virtual_joystick_tests.rs"]
mod virtual_joystick_tests;
