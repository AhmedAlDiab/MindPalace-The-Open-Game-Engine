//! Touch hit testing for the widget tree.
//!
//! The map is rebuilt from the current layout, so it always matches what the
//! player sees. Capacity is fixed: a frame with more widgets simply stops
//! accepting targets instead of allocating.

use mp_ui::UIRect;

/// Maximum hittable widgets per frame (matches [`mp_schema::MAX_UI_WIDGETS`]).
pub const MAX_HIT_TARGETS: usize = mp_schema::MAX_UI_WIDGETS;

/// Canvas-space clip rectangle (distinct from pixel-space GPU `ScissorRect`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasClip(pub UIRect);

impl CanvasClip {
    /// Contains.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        self.0.contains(point)
    }
}

/// One touchable rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTarget {
    /// Index into [`crate::ui::WidgetSet`].
    pub widget: u16,
    /// Node index in the layout, kept for scrolling and drawing.
    pub node: u16,
    /// Rectangle.
    pub rect: UIRect,
    /// Clip rectangle of the enclosing scroll container, if any.
    pub clip: Option<CanvasClip>,
    /// Higher layers win; modals use `1`.
    pub layer: u8,
}

impl HitTarget {
    /// Contains.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        if !self.rect.contains(point) {
            return false;
        }
        match self.clip {
            Some(clip) => clip.contains(point),
            None => true,
        }
    }
}

/// Fixed-capacity set of hit targets.
#[derive(Clone, Debug)]
pub struct HitMap {
    targets: Box<[HitTarget]>,
    len: usize,
    dropped: usize,
}

impl Default for HitMap {
    fn default() -> Self {
        Self::new()
    }
}

impl HitMap {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            targets: std::iter::repeat_n(
                HitTarget {
                    widget: 0,
                    node: 0,
                    rect: UIRect::default(),
                    clip: None,
                    layer: 0,
                },
                MAX_HIT_TARGETS,
            )
            .collect::<Vec<_>>()
            .into_boxed_slice(),
            len: 0,
            dropped: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.len = 0;
        self.dropped = 0;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Add a target. Returns `false` when the map is full.
    pub fn push(&mut self, target: HitTarget) -> bool {
        if self.len >= MAX_HIT_TARGETS {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.targets[self.len] = target;
        self.len += 1;
        true
    }

    /// Dropped.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Drop every target below `min`. Used while a modal is open so taps on
    /// the dimmed backdrop cannot reach the scene widgets behind it.
    pub fn retain_layer(&mut self, min: u8) {
        let mut write = 0;
        for read in 0..self.len {
            if self.targets[read].layer >= min {
                self.targets[write] = self.targets[read];
                write += 1;
            }
        }
        self.len = write;
    }

    /// Widget under `point`: highest layer first, then last pushed on top.
    pub fn hit(&self, point: [f32; 2]) -> Option<u16> {
        self.hit_target(point).map(|target| target.widget)
    }

    /// Effective rectangle and clip of the topmost widget under the point.
    pub fn hit_target(&self, point: [f32; 2]) -> Option<HitTarget> {
        let mut best: Option<HitTarget> = None;
        for target in &self.targets[..self.len] {
            if !target.contains(point) {
                continue;
            }
            best = match best {
                Some(current) if current.layer > target.layer => Some(current),
                _ => Some(*target),
            };
        }
        best
    }

    pub(super) fn target_for(&self, widget: u16) -> Option<HitTarget> {
        self.targets[..self.len]
            .iter()
            .find(|t| t.widget == widget)
            .copied()
    }

    /// Node index of the widget under `point`.
    pub fn hit_node(&self, point: [f32; 2]) -> Option<u16> {
        self.hit_target(point).map(|target| target.node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> UIRect {
        UIRect {
            x,
            y,
            width,
            height,
        }
    }

    fn target(widget: u16, rect: UIRect, layer: u8) -> HitTarget {
        HitTarget {
            widget,
            node: widget,
            rect,
            clip: None,
            layer,
        }
    }

    #[test]
    fn topmost_push_wins_within_a_layer() {
        let mut map = HitMap::new();
        map.push(target(1, rect(0.0, 0.0, 100.0, 100.0), 0));
        map.push(target(2, rect(0.0, 0.0, 100.0, 100.0), 0));
        assert_eq!(map.hit([10.0, 10.0]), Some(2));
    }

    #[test]
    fn a_modal_layer_wins_over_widgets() {
        let mut map = HitMap::new();
        map.push(target(1, rect(0.0, 0.0, 100.0, 100.0), 0));
        map.push(target(9, rect(0.0, 0.0, 100.0, 100.0), 1));
        assert_eq!(map.hit([50.0, 50.0]), Some(9));
    }

    #[test]
    fn misses_and_empty_maps_return_none() {
        let mut map = HitMap::new();
        assert_eq!(map.hit([1.0, 1.0]), None);
        map.push(target(1, rect(0.0, 0.0, 10.0, 10.0), 0));
        assert_eq!(map.hit([50.0, 50.0]), None);
    }

    #[test]
    fn capacity_is_fixed() {
        let mut map = HitMap::new();
        for widget in 0..MAX_HIT_TARGETS {
            assert!(map.push(target(widget as u16, rect(0.0, 0.0, 1.0, 1.0), 0)));
        }
        assert!(!map.push(target(0, rect(0.0, 0.0, 1.0, 1.0), 0)));
    }
}
