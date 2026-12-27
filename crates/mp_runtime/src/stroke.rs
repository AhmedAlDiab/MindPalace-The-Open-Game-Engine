//! Deterministic, fixed-capacity touch stroke capture and segment sweeps.

use crate::stroke_geom::{
    EMPTY_TRACK, Track, free_slot, remap_hits, simplify_path, snap_path, store_targets, sweep_hits,
};
use crate::{TouchEvent, TouchPhase};

/// Maximum strokes constant.
pub const MAX_STROKES: usize = 4;
/// Maximum stroke raw constant.
pub const MAX_STROKE_RAW: usize = 64;
/// Maximum stroke points constant.
pub const MAX_STROKE_POINTS: usize = 32;
/// Maximum sweep targets constant.
pub const MAX_SWEEP_TARGETS: usize = 32;
/// Maximum stroke events constant.
pub const MAX_STROKE_EVENTS: usize = 136;
#[derive(Clone, Copy, Debug, PartialEq)]
/// Stroke config.
pub struct StrokeConfig {
    /// Minimum point distance.
    pub min_point_distance: f32,
    /// Simplify epsilon.
    pub simplify_epsilon: f32,
    /// Grid cell.
    pub grid_cell: f32,
    /// Grid snap.
    pub grid_snap: f32,
}
impl StrokeConfig {
    /// Return `true` if valid.
    pub fn is_valid(&self) -> bool {
        valid_dimension(self.min_point_distance)
            && valid_dimension(self.simplify_epsilon)
            && valid_dimension(self.grid_cell)
            && valid_dimension(self.grid_snap)
    }
}
fn valid_dimension(value: f32) -> bool {
    value.is_finite() && value >= 0.0 && (value * value).is_finite()
}
impl Default for StrokeConfig {
    fn default() -> Self {
        Self {
            min_point_distance: 4.0,
            simplify_epsilon: 2.0,
            grid_cell: 0.0,
            grid_snap: 0.0,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
/// Sweep shape enumeration.
pub enum SweepShape {
    /// Circular sweep target.
    Circle {
        /// Center.
        center: [f32; 2],
        /// Radius.
        radius: f32,
    },
    /// Axis-aligned bounding-box sweep target.
    Aabb {
        /// Minimum.
        min: [f32; 2],
        /// Maximum.
        max: [f32; 2],
    },
}
impl SweepShape {
    /// Return `true` if valid.
    pub fn is_valid(&self) -> bool {
        match *self {
            Self::Circle { center, radius } => valid_circle(center, radius),
            Self::Aabb { min, max } => valid_aabb(min, max),
        }
    }
}
fn valid_point(point: [f32; 2]) -> bool {
    point[0].is_finite() && point[1].is_finite()
}
fn valid_circle(center: [f32; 2], radius: f32) -> bool {
    valid_point(center) && radius.is_finite() && radius >= 0.0
}
fn valid_aabb(min: [f32; 2], max: [f32; 2]) -> bool {
    valid_point(min) && valid_point(max) && min[0] <= max[0] && min[1] <= max[1]
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Sweep target.
pub struct SweepTarget {
    /// Identifier.
    pub id: u32,
    /// Shape.
    pub shape: SweepShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Stroke event enumeration.
pub enum StrokeEvent {
    /// Begin variant.
    Begin {
        /// Pointer identifier.
        pointer_id: u32,
        /// Start.
        start: [f32; 2],
    },
    /// Sweep variant.
    Sweep {
        /// Pointer identifier.
        pointer_id: u32,
        /// Target identifier.
        target_id: u32,
        /// Order.
        order: u32,
    },
    /// End variant.
    End {
        /// Pointer identifier.
        pointer_id: u32,
        /// Points.
        points: u16,
        /// Swept.
        swept: u16,
        /// Whether cancelled is enabled.
        cancelled: bool,
    },
}
const EMPTY_EVENT: StrokeEvent = StrokeEvent::End {
    pointer_id: 0,
    points: 0,
    swept: 0,
    cancelled: false,
};
const EMPTY_TARGET: SweepTarget = SweepTarget {
    id: 0,
    shape: SweepShape::Circle {
        center: [0.0; 2],
        radius: 0.0,
    },
};
/// Fixed-capacity stroke recognizer. Events remain readable until cleared.
#[derive(Clone, Debug)]
pub struct StrokeBuffer {
    config: StrokeConfig,
    tracks: [Track; MAX_STROKES],
    targets: [SweepTarget; MAX_SWEEP_TARGETS],
    target_len: usize,
    events: [StrokeEvent; MAX_STROKE_EVENTS],
    events_len: usize,
    dropped: u32,
}
impl StrokeBuffer {
    /// Create a new instance.
    pub fn new(config: StrokeConfig) -> Self {
        let mut buffer = Self {
            config: StrokeConfig::default(),
            tracks: [EMPTY_TRACK; MAX_STROKES],
            targets: [EMPTY_TARGET; MAX_SWEEP_TARGETS],
            target_len: 0,
            events: [EMPTY_EVENT; MAX_STROKE_EVENTS],
            events_len: 0,
            dropped: 0,
        };
        buffer.set_config(config);
        buffer
    }
    /// Config.
    pub fn config(&self) -> StrokeConfig {
        self.config
    }
    /// Set config.
    pub fn set_config(&mut self, config: StrokeConfig) -> bool {
        if !config.is_valid() {
            log::warn!("invalid StrokeConfig rejected in StrokeBuffer::set_config");
            return false;
        }
        self.config = config;
        true
    }
    /// Set sweep targets.
    pub fn set_sweep_targets(&mut self, targets: &[SweepTarget]) -> usize {
        let (previous, previous_len) = (self.targets, self.target_len);
        self.target_len = store_targets(&mut self.targets, targets);
        remap_hits(
            &mut self.tracks,
            &self.targets[..self.target_len],
            &previous[..previous_len],
        );
        self.target_len
    }
    /// Events.
    pub fn events(&self) -> &[StrokeEvent] {
        &self.events[..self.events_len]
    }
    /// Dropped.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
    pub(crate) fn clear_events(&mut self) {
        self.events_len = 0;
    }
    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.events_len = 0;
        for index in 0..MAX_STROKES {
            if self.tracks[index].active {
                self.finalize(index, true);
            }
            self.tracks[index] = EMPTY_TRACK;
        }
    }
    /// Process.
    pub fn process(&mut self, touches: &[TouchEvent]) {
        for &touch in touches {
            match touch.phase {
                TouchPhase::Down => self.down(touch),
                TouchPhase::Move => self.sample_pointer(touch),
                TouchPhase::Up => self.end_pointer(touch, false),
                TouchPhase::Cancel => self.end_pointer(touch, true),
            }
        }
    }
    /// Path.
    pub fn path(&self, pointer_id: u32) -> &[[f32; 2]] {
        self.tracks
            .iter()
            .find(|track| track.path_len > 0 && track.id == pointer_id)
            .map_or(&[], |track| &track.path[..track.path_len])
    }
    fn find_active(&self, pointer_id: u32) -> Option<usize> {
        self.tracks
            .iter()
            .position(|track| track.active && track.id == pointer_id)
    }
    fn down(&mut self, touch: TouchEvent) {
        if !touch.x.is_finite() || !touch.y.is_finite() {
            return;
        }
        if let Some(index) = self.find_active(touch.pointer_id) {
            self.finalize(index, true);
        }
        let Some(index) = free_slot(&self.tracks, touch.pointer_id) else {
            self.dropped = self.dropped.saturating_add(1);
            return;
        };
        let start = [touch.x, touch.y];
        let track = &mut self.tracks[index];
        *track = EMPTY_TRACK;
        track.id = touch.pointer_id;
        track.active = true;
        track.raw[0] = start;
        track.raw_len = 1;
        self.emit(StrokeEvent::Begin {
            pointer_id: touch.pointer_id,
            start,
        });
    }
    fn sample_pointer(&mut self, touch: TouchEvent) {
        let Some(index) = self.find_active(touch.pointer_id) else {
            return;
        };
        self.accept_sample(index, [touch.x, touch.y], false);
    }
    fn end_pointer(&mut self, touch: TouchEvent, cancelled: bool) {
        let Some(index) = self.find_active(touch.pointer_id) else {
            return;
        };
        self.accept_sample(index, [touch.x, touch.y], true);
        self.finalize(index, cancelled);
    }
    fn accept_sample(&mut self, index: usize, point: [f32; 2], force: bool) {
        if !point[0].is_finite() || !point[1].is_finite() {
            return;
        }
        let last = self.tracks[index].raw[self.tracks[index].raw_len - 1];
        let dx = f64::from(point[0]) - f64::from(last[0]);
        let dy = f64::from(point[1]) - f64::from(last[1]);
        let min = f64::from(self.config.min_point_distance);
        if !force && dx * dx + dy * dy < min * min {
            return;
        }
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        self.sweep_segment(index, last, point);
        let track = &mut self.tracks[index];
        if track.raw_len < MAX_STROKE_RAW {
            track.raw[track.raw_len] = point;
            track.raw_len += 1;
        } else {
            track.raw[MAX_STROKE_RAW - 1] = point;
        }
    }
    fn finalize(&mut self, index: usize, cancelled: bool) {
        let config = self.config;
        let (id, points, swept) = {
            let track = &mut self.tracks[index];
            let raw_len = track.raw_len;
            track.path_len = simplify_path(
                &track.raw[..raw_len],
                &mut track.path,
                config.simplify_epsilon,
            );
            snap_path(
                &mut track.path,
                track.path_len,
                config.grid_cell,
                config.grid_snap,
            );
            track.active = false;
            (track.id, track.path_len as u16, track.swept)
        };
        self.emit(StrokeEvent::End {
            pointer_id: id,
            points,
            swept,
            cancelled,
        });
    }
    fn sweep_segment(&mut self, index: usize, a: [f32; 2], b: [f32; 2]) {
        let targets = &self.targets[..self.target_len];
        let mask = self.tracks[index].hits;
        let mut hits = [(0.0f64, 0usize); MAX_SWEEP_TARGETS];
        let len = sweep_hits(a, b, targets, mask, &mut hits);
        for &(_, target_index) in hits.iter().take(len) {
            let target_id = self.targets[target_index].id;
            let track = &mut self.tracks[index];
            let order = u32::from(track.swept);
            track.hits |= 1u32 << target_index;
            track.swept = track.swept.saturating_add(1);
            let pointer_id = track.id;
            self.emit(StrokeEvent::Sweep {
                pointer_id,
                target_id,
                order,
            });
        }
    }
    fn emit(&mut self, event: StrokeEvent) {
        if self.events_len < MAX_STROKE_EVENTS {
            self.events[self.events_len] = event;
            self.events_len += 1;
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}
