//! Debug overlays for `mp preview`: plain SDF quads, no font or GUI crate.

use mp_core::Aabb2d;
use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, QuadInstance, UILayout};

/// Samples kept in a [`FrameTimeline`] (two seconds at 60 Hz).
pub const TIMELINE_SAMPLES: usize = 120;

const SAFE_COLOR: [f32; 4] = [1.0, 0.35, 0.35, 0.28];
const COLLISION_COLOR: [f32; 4] = [0.2, 1.0, 0.4, 1.0];
const UI_COLOR: [f32; 4] = [0.3, 0.7, 1.0, 0.9];
const FRAME_COLOR: [f32; 4] = [1.0, 0.8, 0.2, 0.9];

/// Which overlays to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayFlags {
    /// Whether safe area is enabled.
    pub safe_area: bool,
    /// Whether collisions is enabled.
    pub collisions: bool,
    /// Whether frame time is enabled.
    pub frame_time: bool,
    /// Whether ui rects is enabled.
    pub ui_rects: bool,
}

impl OverlayFlags {
    /// Parse CLI names: `safe-area`, `collisions`, `fps`, `ui`.
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut flags = Self::default();
        for name in names {
            match name.trim() {
                "safe-area" | "safe_area" => flags.safe_area = true,
                "collisions" => flags.collisions = true,
                "fps" | "frame-time" => flags.frame_time = true,
                "ui" => flags.ui_rects = true,
                _ => log::warn!("unknown overlay {name:?} (safe-area, collisions, fps, ui)"),
            }
        }
        flags
    }

    /// Any.
    pub fn any(self) -> bool {
        self.safe_area || self.collisions || self.frame_time || self.ui_rects
    }
}

/// Fixed ring buffer of frame times in milliseconds.
#[derive(Clone, Debug)]
pub struct FrameTimeline {
    samples: [f32; TIMELINE_SAMPLES],
    next: usize,
    filled: usize,
}

impl Default for FrameTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameTimeline {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            samples: [0.0; TIMELINE_SAMPLES],
            next: 0,
            filled: 0,
        }
    }

    /// Push.
    pub fn push(&mut self, ms: f32) {
        self.samples[self.next] = ms.max(0.0);
        self.next = (self.next + 1) % TIMELINE_SAMPLES;
        self.filled = (self.filled + 1).min(TIMELINE_SAMPLES);
    }

    /// Number of recorded samples.
    pub fn len(&self) -> usize {
        self.filled
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.filled == 0
    }

    /// Mean frame time in milliseconds.
    pub fn average(&self) -> f32 {
        if self.filled == 0 {
            return 0.0;
        }
        self.samples[..self.filled].iter().sum::<f32>() / self.filled as f32
    }

    /// Slowest frame below the 99th percentile.
    pub fn p99(&self) -> f32 {
        if self.filled == 0 {
            return 0.0;
        }
        let mut scratch = [0.0f32; TIMELINE_SAMPLES];
        scratch[..self.filled].copy_from_slice(&self.samples[..self.filled]);
        scratch[..self.filled]
            .sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        let index = ((self.filled as f32 * 0.99).ceil() as usize).saturating_sub(1);
        scratch[index.min(self.filled - 1)]
    }
}

/// Append the enabled overlay quads for one frame.
///
/// `canvas` is the authored canvas size in pixels; the caller passes the real
/// value so overlays never fall back to a guessed resolution. `layout` is only
/// consulted for the optional UI-rect overlay.
pub fn push_overlay_quads(
    flags: OverlayFlags,
    insets: SafeAreaInsets,
    canvas: [f32; 2],
    layout: Option<&UILayout>,
    collisions: &[Aabb2d],
    timeline: &FrameTimeline,
    batch: &mut QuadBatch,
) {
    let first = batch.len();

    if flags.safe_area {
        let top = insets.top as f32;
        let bottom = insets.bottom as f32;
        let left = insets.left as f32;
        let right = insets.right as f32;
        let middle = (canvas[1] - top - bottom).max(0.0);
        // Corner-safe: the left/right bands are inset vertically by the
        // top/bottom bands so no pixel is drawn twice (which would double the
        // alpha and look like a brighter corner).
        push_band(batch, [0.0, 0.0], [canvas[0], top], SAFE_COLOR);
        push_band(
            batch,
            [0.0, canvas[1] - bottom],
            [canvas[0], bottom],
            SAFE_COLOR,
        );
        push_band(batch, [0.0, top], [left, middle], SAFE_COLOR);
        push_band(batch, [canvas[0] - right, top], [right, middle], SAFE_COLOR);
    }

    for quad in &mut batch.instances_mut()[first..] {
        quad.set_screen_space(true);
    }
    if flags.collisions {
        for bounds in collisions {
            let half = [
                (bounds.max[0] - bounds.min[0]) * 0.5,
                (bounds.max[1] - bounds.min[1]) * 0.5,
            ];
            if half[0] <= 0.0 || half[1] <= 0.0 {
                continue;
            }
            let center = [
                (bounds.min[0] + bounds.max[0]) * 0.5,
                (bounds.min[1] + bounds.max[1]) * 0.5,
            ];
            batch.push(QuadInstance::sdf(
                center,
                half,
                0.0,
                0.0,
                [0.0; 4],
                COLLISION_COLOR,
                2.0,
            ));
        }
    }

    let first = batch.len();
    if flags.ui_rects
        && let Some(layout) = layout
    {
        for rect in layout.rects.iter().take(128) {
            if rect.width <= 0.0 || rect.height <= 0.0 {
                continue;
            }
            batch.push(QuadInstance::sdf(
                rect.center(),
                [rect.width * 0.5, rect.height * 0.5],
                0.0,
                0.0,
                [0.0; 4],
                UI_COLOR,
                1.0,
            ));
        }
    }

    if flags.frame_time {
        push_timeline(batch, canvas, timeline);
    }
    for quad in &mut batch.instances_mut()[first..] {
        quad.set_screen_space(true);
    }
}

fn push_timeline(batch: &mut QuadBatch, canvas: [f32; 2], timeline: &FrameTimeline) {
    if canvas[0] <= 24.0 || canvas[1] <= 24.0 {
        return;
    }
    let width = 320.0f32.min(canvas[0] - 20.0);
    let height = 80.0f32;
    let origin = [10.0, 10.0];
    push_band(batch, origin, [width, height], [0.0, 0.0, 0.0, 0.45]);
    if timeline.is_empty() {
        return;
    }
    // 16.6 ms fills the bar; a 60 ms frame would clip, so scale to the worst.
    let scale = timeline.p99().max(16.6);
    let slots = TIMELINE_SAMPLES.min(timeline.len());
    let step = width / slots as f32;
    for index in 0..slots {
        let ms =
            timeline.samples[(timeline.next + TIMELINE_SAMPLES - slots + index) % TIMELINE_SAMPLES];
        let bar = (ms / scale).clamp(0.0, 1.0) * height;
        let x = origin[0] + index as f32 * step;
        push_band(
            batch,
            [x, origin[1] + height - bar],
            [step.max(1.0) - 0.5, bar],
            FRAME_COLOR,
        );
    }
}

fn push_band(batch: &mut QuadBatch, origin: [f32; 2], size: [f32; 2], color: [f32; 4]) {
    if size[0] <= 0.0 || size[1] <= 0.0 {
        return;
    }
    batch.push(QuadInstance::sdf(
        [origin[0] + size[0] * 0.5, origin[1] + size[1] * 0.5],
        [size[0] * 0.5, size[1] * 0.5],
        0.0,
        0.0,
        color,
        [0.0; 4],
        0.0,
    ));
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
