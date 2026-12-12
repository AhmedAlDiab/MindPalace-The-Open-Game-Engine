//! Debug overlays for `mp preview`: plain SDF quads, no font or GUI crate.

use mp_core::Aabb2d;
use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, QuadInstance, UILayout};

/// Samples kept in a [`FrameTimeline`] (two seconds at 60 Hz).
pub const TIMELINE_SAMPLES: usize = 120;
/// Canvas used when no layout is available to measure.
pub const DEFAULT_CANVAS: [f32; 2] = [1080.0, 2400.0];

const SAFE_COLOR: [f32; 4] = [1.0, 0.35, 0.35, 0.28];
const COLLISION_COLOR: [f32; 4] = [0.2, 1.0, 0.4, 1.0];
const UI_COLOR: [f32; 4] = [0.3, 0.7, 1.0, 0.9];
const FRAME_COLOR: [f32; 4] = [1.0, 0.8, 0.2, 0.9];

/// Which overlays to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayFlags {
    pub safe_area: bool,
    pub collisions: bool,
    pub frame_time: bool,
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
    pub fn new() -> Self {
        Self {
            samples: [0.0; TIMELINE_SAMPLES],
            next: 0,
            filled: 0,
        }
    }

    pub fn push(&mut self, ms: f32) {
        self.samples[self.next] = ms.max(0.0);
        self.next = (self.next + 1) % TIMELINE_SAMPLES;
        self.filled = (self.filled + 1).min(TIMELINE_SAMPLES);
    }

    /// Number of recorded samples.
    pub fn len(&self) -> usize {
        self.filled
    }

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
pub fn push_overlay_quads(
    flags: OverlayFlags,
    insets: SafeAreaInsets,
    layout: Option<&UILayout>,
    collisions: &[Aabb2d],
    timeline: &FrameTimeline,
    batch: &mut QuadBatch,
) {
    let first = batch.len();
    let canvas = layout
        .and_then(|layout| layout.root())
        .map(|root| [root.width, root.height])
        .unwrap_or(DEFAULT_CANVAS);

    if flags.safe_area {
        push_band(
            batch,
            [0.0, 0.0],
            [canvas[0], insets.top as f32],
            SAFE_COLOR,
        );
        push_band(
            batch,
            [0.0, canvas[1] - insets.bottom as f32],
            [canvas[0], insets.bottom as f32],
            SAFE_COLOR,
        );
        push_band(
            batch,
            [0.0, 0.0],
            [insets.left as f32, canvas[1]],
            SAFE_COLOR,
        );
        push_band(
            batch,
            [canvas[0] - insets.right as f32, 0.0],
            [insets.right as f32, canvas[1]],
            SAFE_COLOR,
        );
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
mod tests {
    use super::*;

    #[test]
    fn timeline_tracks_average_and_p99() {
        let mut timeline = FrameTimeline::new();
        for _ in 0..10 {
            timeline.push(10.0);
        }
        timeline.push(200.0);
        assert!((timeline.average() - (300.0 / 11.0)).abs() < 0.01);
        assert_eq!(timeline.p99(), 200.0);
        assert_eq!(timeline.len(), 11);
    }

    #[test]
    fn flags_parse_from_cli_names() {
        let flags = OverlayFlags::from_names(["safe-area", "fps", "ui"]);
        assert!(flags.safe_area && flags.frame_time && flags.ui_rects);
        assert!(!flags.collisions);
        assert!(!OverlayFlags::default().any());
    }

    #[test]
    fn disabled_flags_add_no_quads() {
        let mut batch = QuadBatch::with_capacity(64);
        batch.clear();
        let timeline = FrameTimeline::new();
        push_overlay_quads(
            OverlayFlags::default(),
            SafeAreaInsets::new(10, 20, 10, 20),
            None,
            &[],
            &timeline,
            &mut batch,
        );
        assert!(batch.is_empty());
    }

    #[test]
    fn safe_area_and_collisions_add_quads() {
        let mut batch = QuadBatch::with_capacity(64);
        batch.clear();
        let timeline = FrameTimeline::new();
        let bounds = [Aabb2d::new([100.0, 100.0], [200.0, 160.0])];
        let flags = OverlayFlags {
            safe_area: true,
            collisions: true,
            ..OverlayFlags::default()
        };
        push_overlay_quads(
            flags,
            SafeAreaInsets::new(30, 60, 30, 90),
            None,
            &bounds,
            &timeline,
            &mut batch,
        );
        assert!(batch.instances().len() >= 5);
    }
}
