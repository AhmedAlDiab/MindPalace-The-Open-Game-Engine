//! Zero-allocation vector sparkline, waveform, and radar plotters over [`PolygonBatch`].

use crate::polygon::{PolygonBatch, PolygonVertex, finite2, finite4};
use crate::ribbon::{RibbonStyle, push_polyline};

/// Visual styling shared by vector plotters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotStyle {
    /// Stroke width.
    pub stroke_width: f32,
    /// Stroke color.
    pub stroke_color: [f32; 4],
    /// Fill color.
    pub fill_color: Option<[f32; 4]>,
    /// Guide color.
    pub guide_color: Option<[f32; 4]>,
}

impl Default for PlotStyle {
    fn default() -> Self {
        Self {
            stroke_width: 2.0,
            stroke_color: [0.3, 0.85, 1.0, 1.0],
            fill_color: Some([0.3, 0.85, 1.0, 0.25]),
            guide_color: Some([1.0, 1.0, 1.0, 0.2]),
        }
    }
}

/// Plot a normalized sparkline inside `bounds` (`[x, y, width, height]`).
/// Supports up to 256 samples with zero heap allocations.
pub fn plot_sparkline(
    batch: &mut PolygonBatch,
    bounds: [f32; 4],
    samples: &[f32],
    style: PlotStyle,
) {
    let [bx, by, bw, bh] = bounds;
    if samples.len() < 2
        || !finite4(bounds)
        || bw <= 0.0
        || bh <= 0.0
        || !finite4(style.stroke_color)
    {
        return;
    }
    let count = samples.len().min(256);
    let (mut min_v, mut max_v) = (f32::INFINITY, f32::NEG_INFINITY);
    for &s in &samples[..count] {
        if s.is_finite() {
            min_v = min_v.min(s);
            max_v = max_v.max(s);
        }
    }
    if !min_v.is_finite() || !max_v.is_finite() {
        return;
    }
    let span = (max_v - min_v).max(1e-6);
    let mut pts = [[0.0_f32, 0.0_f32]; 256];
    let step_x = bw / (count - 1) as f32;
    for i in 0..count {
        let s = if samples[i].is_finite() {
            samples[i]
        } else {
            min_v
        };
        let norm = ((s - min_v) / span).clamp(0.0, 1.0);
        pts[i] = [bx + step_x * i as f32, by + bh * (1.0 - norm)];
    }
    if let Some(fill) = style.fill_color
        && finite4(fill)
    {
        let base_y = by + bh;
        for i in 0..(count - 1) {
            let p0 = PolygonVertex::new(pts[i], fill);
            let p1 = PolygonVertex::new(pts[i + 1], fill);
            let p2 = PolygonVertex::new([pts[i + 1][0], base_y], fill);
            let p3 = PolygonVertex::new([pts[i][0], base_y], fill);
            batch.push_quad(p0, p1, p2, p3);
        }
    }
    push_polyline(
        batch,
        &pts[..count],
        RibbonStyle {
            width: style.stroke_width,
            color: style.stroke_color,
        },
    );
}

/// Plot a centered bipolar waveform (`samples` clamped to `[-1.0, 1.0]`).
pub fn plot_waveform(
    batch: &mut PolygonBatch,
    bounds: [f32; 4],
    samples: &[f32],
    style: PlotStyle,
) {
    let [bx, by, bw, bh] = bounds;
    if samples.is_empty()
        || !finite4(bounds)
        || bw <= 0.0
        || bh <= 0.0
        || !finite4(style.stroke_color)
    {
        return;
    }
    let mid_y = by + bh * 0.5;
    if let Some(guide) = style.guide_color {
        push_polyline(
            batch,
            &[[bx, mid_y], [bx + bw, mid_y]],
            RibbonStyle {
                width: 1.0,
                color: guide,
            },
        );
    }
    let count = samples.len().min(256);
    let slot_w = bw / count as f32;
    let bar_hw = (slot_w * 0.35).max(0.5);
    let half_height = bh * 0.48;
    for (i, &raw) in samples.iter().take(count).enumerate() {
        let sample = if raw.is_finite() {
            raw.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        if sample == 0.0 {
            continue;
        }
        let y_end = mid_y + sample * half_height;
        let (y_top, y_bot) = if y_end < mid_y {
            (y_end, mid_y)
        } else {
            (mid_y, y_end)
        };
        let cx = bx + (i as f32 + 0.5) * slot_w;
        batch.push_quad(
            PolygonVertex::new([cx - bar_hw, y_top], style.stroke_color),
            PolygonVertex::new([cx + bar_hw, y_top], style.stroke_color),
            PolygonVertex::new([cx + bar_hw, y_bot], style.stroke_color),
            PolygonVertex::new([cx - bar_hw, y_bot], style.stroke_color),
        );
    }
}

/// Plot a radar chart for `3..=32` normalized axes (`[0.0, 1.0]`).
pub fn plot_radar(
    batch: &mut PolygonBatch,
    center: [f32; 2],
    radius: f32,
    axes: &[f32],
    style: PlotStyle,
) {
    let n = axes.len();
    if !(3..=32).contains(&n) || !finite2(center) || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let mut ring_pts = [[0.0_f32, 0.0_f32]; 33];
    let mut data_pts = [[0.0_f32, 0.0_f32]; 33];
    let step = core::f32::consts::TAU / n as f32;
    for i in 0..n {
        let angle = -core::f32::consts::FRAC_PI_2 + step * i as f32;
        let (s, c) = mp_core::sin_cos_rad(angle);
        let val = if axes[i].is_finite() {
            axes[i].clamp(0.0, 1.0)
        } else {
            0.0
        };
        ring_pts[i] = [center[0] + c * radius, center[1] + s * radius];
        data_pts[i] = [center[0] + c * radius * val, center[1] + s * radius * val];
    }
    ring_pts[n] = ring_pts[0];
    data_pts[n] = data_pts[0];

    if let Some(guide) = style.guide_color {
        push_polyline(
            batch,
            &ring_pts[..=n],
            RibbonStyle {
                width: 1.0,
                color: guide,
            },
        );
    }
    if let Some(fill) = style.fill_color {
        batch.push_polygon(&data_pts[..n], fill);
    }
    push_polyline(
        batch,
        &data_pts[..=n],
        RibbonStyle {
            width: style.stroke_width,
            color: style.stroke_color,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_waveform_renders_signed_bipolar_bars_and_skips_silence() {
        let mut batch = PolygonBatch::with_capacity(32, 64);
        let style = PlotStyle {
            guide_color: None,
            ..PlotStyle::default()
        };
        plot_waveform(
            &mut batch,
            [0.0, 0.0, 90.0, 100.0],
            &[0.0, 0.5, -0.5],
            style,
        );
        // Silence emits no quad; +0.5 and -0.5 emit one quad (4 verts) each.
        assert_eq!(batch.vertices().len(), 8);
        let mid_y = 50.0;
        let pos_ys: Vec<f32> = batch.vertices()[..4].iter().map(|v| v.pos[1]).collect();
        let neg_ys: Vec<f32> = batch.vertices()[4..].iter().map(|v| v.pos[1]).collect();
        assert!(pos_ys.iter().all(|&y| y >= mid_y));
        assert!(neg_ys.iter().all(|&y| y <= mid_y));
    }
}
