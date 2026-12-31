//! Deterministic, fixed-capacity touch gesture recognition.

use crate::{TouchEvent, TouchPhase};

#[path = "gestures/multi.rs"]
mod multi;

/// Maximum gesture pointers constant.
pub const MAX_GESTURE_POINTERS: usize = 4;
/// Maximum gesture events constant.
pub const MAX_GESTURE_EVENTS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Swipe dir4 enumeration.
pub enum SwipeDir4 {
    /// Up variant.
    Up,
    /// Right variant.
    Right,
    /// Down variant.
    Down,
    /// Left variant.
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Swipe dir8 enumeration.
pub enum SwipeDir8 {
    /// Up variant.
    Up,
    /// Up right variant.
    UpRight,
    /// Right variant.
    Right,
    /// Down right variant.
    DownRight,
    /// Down variant.
    Down,
    /// Down left variant.
    DownLeft,
    /// Left variant.
    Left,
    /// Up left variant.
    UpLeft,
}

impl SwipeDir4 {
    /// Construct from delta.
    pub fn from_delta(dx: f32, dy: f32) -> Self {
        if dx.abs() >= dy.abs() {
            if dx >= 0.0 { Self::Right } else { Self::Left }
        } else if dy >= 0.0 {
            Self::Down
        } else {
            Self::Up
        }
    }
}

impl SwipeDir8 {
    /// Construct from delta.
    pub fn from_delta(dx: f32, dy: f32) -> Self {
        // Avoid libm/trigonometry in the fixed input path.  The diagonal
        // boundaries are tan(22.5 degrees) and its reciprocal.
        const TAN_22_5: f32 = 0.41421356;
        let ax = dx.abs();
        let ay = dy.abs();
        if ax >= ay {
            if ay <= ax * TAN_22_5 {
                if dx >= 0.0 { Self::Right } else { Self::Left }
            } else if dx >= 0.0 {
                if dy >= 0.0 {
                    Self::DownRight
                } else {
                    Self::UpRight
                }
            } else if dy >= 0.0 {
                Self::DownLeft
            } else {
                Self::UpLeft
            }
        } else if ax <= ay * TAN_22_5 {
            if dy >= 0.0 { Self::Down } else { Self::Up }
        } else if dx >= 0.0 {
            if dy >= 0.0 {
                Self::DownRight
            } else {
                Self::UpRight
            }
        } else if dy >= 0.0 {
            Self::DownLeft
        } else {
            Self::UpLeft
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Gesture kind enumeration.
pub enum GestureKind {
    /// Tap variant.
    Tap,
    /// Long press variant.
    LongPress {
        /// Position.
        pos: [f32; 2],
        /// Held ticks.
        held_ticks: u64,
    },
    /// Swipe variant.
    Swipe {
        /// Dir4.
        dir4: SwipeDir4,
        /// Dir8.
        dir8: SwipeDir8,
    },
    /// Drag start variant.
    DragStart,
    /// Drag move variant.
    DragMove,
    /// Drag end variant.
    DragEnd {
        /// Whether cancelled is enabled.
        cancelled: bool,
    },
    /// Two-finger pinch emitted only when [`GestureConfig::multi_touch`] is `true`.
    Pinch {
        /// Center.
        center: [f32; 2],
        /// Scale.
        scale: f32,
        /// Delta.
        delta: f32,
    },
    /// Two-finger tap emitted only when [`GestureConfig::multi_touch`] is `true`.
    TwoFingerTap {
        /// Center.
        center: [f32; 2],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Gesture event.
pub struct GestureEvent {
    /// Pointer identifier.
    pub pointer_id: u32,
    /// Kind.
    pub kind: GestureKind,
    /// Start.
    pub start: [f32; 2],
    /// End.
    pub end: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Gesture config.
pub struct GestureConfig {
    /// Tap maximum ticks.
    pub tap_max_ticks: u64,
    /// Tap maximum distance.
    pub tap_max_distance: f32,
    /// Drag start distance.
    pub drag_start_distance: f32,
    /// Swipe minimum distance.
    pub swipe_min_distance: f32,
    /// Maximum ticks between pointer down and up for a gesture to qualify as a swipe.
    pub swipe_max_ticks: u64,
    /// Long press ticks.
    pub long_press_ticks: u64,
    /// When `false` (default), a second pointer preserves an established drag
    /// but suppresses new gestures until all tracked pointers lift or cancel.
    /// When `true`, up to `MAX_GESTURE_POINTERS` pointers act independently.
    pub multi_touch: bool,
}

impl GestureConfig {
    /// True when all pixel-distance thresholds are finite, non-negative, and
    /// square without overflowing to infinity.
    pub fn is_valid(&self) -> bool {
        is_valid_distance(self.tap_max_distance)
            && is_valid_distance(self.drag_start_distance)
            && is_valid_distance(self.swipe_min_distance)
    }
}

fn is_valid_distance(value: f32) -> bool {
    value.is_finite() && value >= 0.0 && (value * value).is_finite()
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            tap_max_ticks: 18,
            tap_max_distance: 16.0,
            drag_start_distance: 12.0,
            swipe_min_distance: 48.0,
            swipe_max_ticks: 36,
            long_press_ticks: 30,
            multi_touch: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PointerTrack {
    id: u32,
    start: [f32; 2],
    last: [f32; 2],
    down_tick: u64,
    drag: bool,
    crossed_drag_slop: bool,
    long_press_emitted: bool,
    long_press_cancelled: bool,
    active: bool,
}

impl Default for PointerTrack {
    fn default() -> Self {
        Self {
            id: 0,
            start: [0.0; 2],
            last: [0.0; 2],
            down_tick: 0,
            drag: false,
            crossed_drag_slop: false,
            long_press_emitted: false,
            long_press_cancelled: false,
            active: false,
        }
    }
}

/// Fixed-capacity recognizer. Events are valid until the next `process` call.
#[derive(Clone, Debug)]
pub struct GestureRecognizer {
    config: GestureConfig,
    tracks: [PointerTrack; MAX_GESTURE_POINTERS],
    events: [GestureEvent; MAX_GESTURE_EVENTS],
    events_len: usize,
    multi: multi::MultiTouchState,
    suppressed: bool,
    dropped: u32,
}

impl GestureRecognizer {
    /// Create a new instance.
    pub fn new(config: GestureConfig) -> Self {
        let config = if config.is_valid() {
            config
        } else {
            log::warn!("invalid GestureConfig rejected in GestureRecognizer::new; using default");
            GestureConfig::default()
        };
        Self {
            config,
            tracks: [PointerTrack::default(); MAX_GESTURE_POINTERS],
            events: [GestureEvent::default(); MAX_GESTURE_EVENTS],
            events_len: 0,
            multi: multi::MultiTouchState::default(),
            suppressed: false,
            dropped: 0,
        }
    }

    /// Config.
    pub fn config(&self) -> GestureConfig {
        self.config
    }

    /// Set config.
    pub fn set_config(&mut self, config: GestureConfig) -> bool {
        if !config.is_valid() {
            log::warn!("invalid GestureConfig rejected in GestureRecognizer::set_config");
            return false;
        }
        self.config = config;
        true
    }

    /// Events.
    pub fn events(&self) -> &[GestureEvent] {
        &self.events[..self.events_len]
    }

    /// Dropped.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Abort every active track. An active drag ends with one
    /// [`GestureKind::DragEnd`] carrying `cancelled: true`; every other event is
    /// discarded, so a host that releases a grab on `DragEnd` still sees it.
    pub fn clear(&mut self) {
        self.clear_events();
        for i in 0..self.tracks.len() {
            self.cancel_drag(i);
            self.tracks[i].active = false;
        }
        self.multi.clear();
        self.suppressed = false;
    }

    pub(crate) fn clear_events(&mut self) {
        self.events_len = 0;
    }

    /// Process.
    pub fn process(&mut self, tick: u64, touches: &[TouchEvent]) {
        self.clear_events();
        for &touch in touches {
            self.process_one(tick, touch);
        }
        self.emit_long_presses(tick);
    }

    fn process_one(&mut self, tick: u64, touch: TouchEvent) {
        match touch.phase {
            TouchPhase::Down => self.down(tick, touch),
            TouchPhase::Move => self.move_pointer(touch),
            TouchPhase::Up | TouchPhase::Cancel => self.up(tick, touch),
        }
    }

    fn down(&mut self, tick: u64, touch: TouchEvent) {
        let existing = self.find(touch.pointer_id);
        if let Some(index) = existing {
            self.cancel_drag(index);
        }
        let slot = existing.or_else(|| self.tracks.iter().position(|track| !track.active));
        let Some(index) = slot else {
            if self.config.multi_touch {
                self.dropped = self.dropped.saturating_add(1);
            } else {
                self.suppressed = true;
            }
            return;
        };
        if !self.config.multi_touch
            && self
                .tracks
                .iter()
                .any(|track| track.active && track.id != touch.pointer_id)
        {
            // Gate new gestures only. The existing drag keeps its pointer and history.
            self.suppressed = true;
        }
        self.tracks[index] = PointerTrack {
            id: touch.pointer_id,
            start: [touch.x, touch.y],
            last: [touch.x, touch.y],
            down_tick: tick,
            drag: false,
            crossed_drag_slop: false,
            long_press_emitted: false,
            long_press_cancelled: false,
            active: true,
        };
        if self.config.multi_touch {
            let active_count = self.tracks.iter().filter(|t| t.active).count();
            let other = self
                .tracks
                .iter()
                .find(|t| t.active && t.id != touch.pointer_id)
                .map(|t| (t.id, t.last, t.down_tick, t.drag));
            self.multi.on_down(
                tick,
                touch.pointer_id,
                [touch.x, touch.y],
                active_count,
                other,
            );
        }
    }

    fn cancel_drag(&mut self, index: usize) {
        let track = self.tracks[index];
        if track.active && track.drag {
            self.emit(GestureEvent {
                pointer_id: track.id,
                kind: GestureKind::DragEnd { cancelled: true },
                start: track.start,
                end: track.last,
            });
            self.tracks[index].drag = false;
        }
    }

    fn move_pointer(&mut self, touch: TouchEvent) {
        let Some(index) = self.find(touch.pointer_id) else {
            return;
        };
        let track = self.tracks[index];
        self.tracks[index].last = [touch.x, touch.y];
        let dx = touch.x - track.start[0];
        let dy = touch.y - track.start[1];
        let distance_sq = dx * dx + dy * dy;
        if distance_sq > self.config.tap_max_distance * self.config.tap_max_distance {
            self.tracks[index].long_press_cancelled = true;
        }
        if distance_sq >= self.config.drag_start_distance * self.config.drag_start_distance {
            // Remember that the drag threshold was crossed even while suppressed
            // by another pointer, so a later return cannot become a Tap.
            self.tracks[index].crossed_drag_slop = true;
        }
        if !self.suppressed
            && !track.drag
            && distance_sq >= self.config.drag_start_distance * self.config.drag_start_distance
        {
            self.tracks[index].drag = true;
            self.emit(GestureEvent {
                pointer_id: track.id,
                kind: GestureKind::DragStart,
                start: track.start,
                end: [touch.x, touch.y],
            });
        } else if track.drag {
            self.emit(GestureEvent {
                pointer_id: track.id,
                kind: GestureKind::DragMove,
                start: track.start,
                end: [touch.x, touch.y],
            });
        }
        if self.config.multi_touch
            && let Some(event) =
                self.multi
                    .on_move(&self.config, touch.pointer_id, [touch.x, touch.y])
        {
            self.emit(event);
        }
    }

    fn up(&mut self, tick: u64, touch: TouchEvent) {
        let Some(index) = self.find(touch.pointer_id) else {
            return;
        };
        let track = self.tracks[index];
        self.tracks[index].active = false;
        self.tracks[index].last = [touch.x, touch.y];
        if touch.phase == TouchPhase::Cancel {
            if track.drag {
                self.emit(GestureEvent {
                    pointer_id: track.id,
                    kind: GestureKind::DragEnd { cancelled: true },
                    start: track.start,
                    end: [touch.x, touch.y],
                });
            }
        } else if track.drag {
            let dx = touch.x - track.start[0];
            let dy = touch.y - track.start[1];
            let distance_sq = dx * dx + dy * dy;
            let held_ticks = tick.saturating_sub(track.down_tick);
            if distance_sq >= self.config.swipe_min_distance * self.config.swipe_min_distance
                && held_ticks <= self.config.swipe_max_ticks
            {
                self.emit(GestureEvent {
                    pointer_id: track.id,
                    kind: GestureKind::Swipe {
                        dir4: SwipeDir4::from_delta(dx, dy),
                        dir8: SwipeDir8::from_delta(dx, dy),
                    },
                    start: track.start,
                    end: [touch.x, touch.y],
                });
            }
            self.emit(GestureEvent {
                pointer_id: track.id,
                kind: GestureKind::DragEnd { cancelled: false },
                start: track.start,
                end: [touch.x, touch.y],
            });
        } else if !self.suppressed {
            let dx = touch.x - track.start[0];
            let dy = touch.y - track.start[1];
            let distance_sq = dx * dx + dy * dy;
            let crossed_slop = track.crossed_drag_slop
                || distance_sq >= self.config.drag_start_distance * self.config.drag_start_distance;
            if distance_sq >= self.config.swipe_min_distance * self.config.swipe_min_distance
                && tick.saturating_sub(track.down_tick) <= self.config.swipe_max_ticks
            {
                self.emit(GestureEvent {
                    pointer_id: track.id,
                    kind: GestureKind::Swipe {
                        dir4: SwipeDir4::from_delta(dx, dy),
                        dir8: SwipeDir8::from_delta(dx, dy),
                    },
                    start: track.start,
                    end: [touch.x, touch.y],
                });
            } else if !crossed_slop
                && !track.long_press_emitted
                && distance_sq <= self.config.tap_max_distance * self.config.tap_max_distance
            {
                self.emit(GestureEvent {
                    pointer_id: track.id,
                    kind: GestureKind::Tap,
                    start: track.start,
                    end: [touch.x, touch.y],
                });
            }
        }
        if self.config.multi_touch {
            let remaining = self.tracks.iter().filter(|t| t.active).count();
            if let Some(event) = self.multi.on_up(
                &self.config,
                tick,
                touch.pointer_id,
                [touch.x, touch.y],
                touch.phase == TouchPhase::Cancel,
                remaining,
            ) {
                self.emit(event);
            }
        }
        if !self.tracks.iter().any(|track| track.active) {
            self.suppressed = false;
        }
    }

    fn emit_long_presses(&mut self, tick: u64) {
        for index in 0..self.tracks.len() {
            let track = self.tracks[index];
            if !track.active
                || track.drag
                || track.long_press_emitted
                || track.long_press_cancelled
                || self.suppressed
                || tick.saturating_sub(track.down_tick) < self.config.long_press_ticks
            {
                continue;
            }
            let held_ticks = tick.saturating_sub(track.down_tick);
            self.emit(GestureEvent {
                pointer_id: track.id,
                kind: GestureKind::LongPress {
                    pos: track.last,
                    held_ticks,
                },
                start: track.start,
                end: track.last,
            });
            self.tracks[index].long_press_emitted = true;
        }
    }

    fn find(&self, id: u32) -> Option<usize> {
        self.tracks
            .iter()
            .position(|track| track.active && track.id == id)
    }

    fn emit(&mut self, event: GestureEvent) {
        if self.events_len < MAX_GESTURE_EVENTS {
            self.events[self.events_len] = event;
            self.events_len += 1;
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

impl Default for GestureEvent {
    fn default() -> Self {
        Self {
            pointer_id: 0,
            kind: GestureKind::Tap,
            start: [0.0; 2],
            end: [0.0; 2],
        }
    }
}

#[cfg(test)]
#[path = "gestures_tests.rs"]
mod gestures_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
        TouchEvent {
            pointer_id: id,
            x,
            y,
            phase,
            timestamp_us: 0,
        }
    }

    #[test]
    fn tap_and_swipe_are_deterministic() {
        let mut recognizer = GestureRecognizer::new(GestureConfig::default());
        recognizer.process(
            1,
            &[
                event(0, TouchPhase::Down, 0., 0.),
                event(0, TouchPhase::Up, 0., 0.),
            ],
        );
        assert_eq!(recognizer.events()[0].kind, GestureKind::Tap);
        recognizer.process(
            2,
            &[
                event(0, TouchPhase::Down, 0., 0.),
                event(0, TouchPhase::Up, 60., -1.),
            ],
        );
        assert_eq!(
            recognizer.events()[0].kind,
            GestureKind::Swipe {
                dir4: SwipeDir4::Right,
                dir8: SwipeDir8::Right
            }
        );
    }

    #[test]
    fn fast_flick_after_drag_start_emits_swipe_and_drag_end() {
        let mut recognizer = GestureRecognizer::new(GestureConfig::default());
        recognizer.process(1, &[event(0, TouchPhase::Down, 0., 0.)]);
        recognizer.process(
            2,
            &[
                event(0, TouchPhase::Move, 14., 0.),
                event(0, TouchPhase::Move, 64., 0.),
            ],
        );
        recognizer.process(3, &[event(0, TouchPhase::Up, 64., 0.)]);
        assert!(recognizer.events().iter().any(|event| {
            event.kind
                == GestureKind::Swipe {
                    dir4: SwipeDir4::Right,
                    dir8: SwipeDir8::Right,
                }
        }));
        assert!(
            recognizer
                .events()
                .iter()
                .any(|event| event.kind == GestureKind::DragEnd { cancelled: false })
        );
    }

    #[test]
    fn long_press_is_emitted_once_and_owns_release() {
        let mut recognizer = GestureRecognizer::new(GestureConfig {
            long_press_ticks: 3,
            ..GestureConfig::default()
        });
        recognizer.process(1, &[event(7, TouchPhase::Down, 4., 5.)]);
        recognizer.process(2, &[]);
        assert!(recognizer.events().is_empty());
        recognizer.process(4, &[]);
        assert_eq!(recognizer.events().len(), 1);
        assert_eq!(
            recognizer.events()[0].kind,
            GestureKind::LongPress {
                pos: [4., 5.],
                held_ticks: 3,
            }
        );
        recognizer.process(5, &[]);
        assert!(recognizer.events().is_empty());
        recognizer.process(6, &[event(7, TouchPhase::Up, 4., 5.)]);
        assert!(recognizer.events().is_empty());
    }

    #[test]
    fn release_after_tap_window_before_long_press_is_still_a_tap() {
        for held in [GestureConfig::default().tap_max_ticks + 1, 24, 29] {
            let mut recognizer = GestureRecognizer::new(GestureConfig::default());
            recognizer.process(0, &[event(7, TouchPhase::Down, 4., 5.)]);
            recognizer.process(held, &[event(7, TouchPhase::Up, 4., 5.)]);
            assert_eq!(recognizer.events().len(), 1, "held {held}");
            assert_eq!(recognizer.events()[0].kind, GestureKind::Tap);
        }
    }

    #[test]
    fn returning_inside_tap_slop_does_not_restore_long_press() {
        let mut recognizer = GestureRecognizer::new(GestureConfig {
            drag_start_distance: 100.,
            long_press_ticks: 3,
            ..GestureConfig::default()
        });
        recognizer.process(1, &[event(0, TouchPhase::Down, 0., 0.)]);
        recognizer.process(2, &[event(0, TouchPhase::Move, 20., 0.)]);
        recognizer.process(3, &[event(0, TouchPhase::Move, 4., 0.)]);
        recognizer.process(5, &[]);
        assert!(recognizer.events().is_empty());
        recognizer.process(6, &[event(0, TouchPhase::Up, 4., 0.)]);
        assert_eq!(recognizer.events()[0].kind, GestureKind::Tap);
    }

    #[test]
    fn second_pointer_preserves_drag_until_clear_or_duplicate_down() {
        for clear in [true, false] {
            let mut recognizer = GestureRecognizer::new(GestureConfig::default());
            recognizer.process(0, &[event(0, TouchPhase::Down, 0., 0.)]);
            recognizer.process(1, &[event(0, TouchPhase::Move, 20., 0.)]);
            assert_eq!(recognizer.events()[0].kind, GestureKind::DragStart);
            recognizer.process(2, &[event(1, TouchPhase::Down, 5., 5.)]);
            assert!(recognizer.events().is_empty());
            recognizer.process(3, &[event(0, TouchPhase::Move, 80., 0.)]);
            assert_eq!(recognizer.events()[0].kind, GestureKind::DragMove);
            if clear {
                recognizer.clear();
            } else {
                recognizer.process(4, &[event(0, TouchPhase::Down, 10., 0.)]);
            }
            assert_eq!(
                recognizer.events(),
                &[GestureEvent {
                    pointer_id: 0,
                    kind: GestureKind::DragEnd { cancelled: true },
                    start: [0., 0.],
                    end: [80., 0.],
                }]
            );
            recognizer.process(5, &[event(0, TouchPhase::Up, 10., 0.)]);
            assert!(recognizer.events().is_empty());
        }
    }

    #[test]
    fn deliberate_swipe_over_300ms_emits_swipe_within_swipe_max_ticks() {
        let cfg = GestureConfig::default();
        assert!(cfg.swipe_max_ticks > cfg.tap_max_ticks);
        let mut recognizer = GestureRecognizer::new(cfg);
        // 24 ticks (400 ms) exceeds tap_max_ticks (18) but fits swipe_max_ticks (36).
        recognizer.process(0, &[event(1, TouchPhase::Down, 0., 0.)]);
        recognizer.process(24, &[event(1, TouchPhase::Up, 80., 0.)]);
        assert_eq!(recognizer.events().len(), 1);
        assert!(matches!(
            recognizer.events()[0].kind,
            GestureKind::Swipe {
                dir4: SwipeDir4::Right,
                ..
            }
        ));

        // Beyond swipe_max_ticks (37 ticks), no Swipe is emitted.
        let mut slow = GestureRecognizer::new(cfg);
        slow.process(0, &[event(2, TouchPhase::Down, 0., 0.)]);
        slow.process(
            cfg.swipe_max_ticks + 1,
            &[event(2, TouchPhase::Up, 80., 0.)],
        );
        assert!(slow.events().is_empty());
    }
}
