//! Fail-closed font gate (`CR-01`): rejects OpenType `fvar` variable fonts and
//! glyphs with genuine interior contour self-intersections before MSDF baking.

use std::path::Path;

use fdsm_ttf_parser::ttf_parser::{Face, GlyphId, OutlineBuilder};

#[derive(Clone, Copy, Debug)]
struct Segment {
    contour: usize,
    index: usize,
    a: [f64; 2],
    b: [f64; 2],
}

#[derive(Default)]
struct OutlineCollector {
    segments: Vec<Segment>,
    contour: usize,
    contour_index: usize,
    start: [f64; 2],
    current: [f64; 2],
    in_contour: bool,
}

impl OutlineCollector {
    fn push_line(&mut self, to: [f64; 2]) {
        let from = self.current;
        if (to[0] - from[0]).abs() > 1e-6 || (to[1] - from[1]).abs() > 1e-6 {
            self.segments.push(Segment {
                contour: self.contour,
                index: self.contour_index,
                a: from,
                b: to,
            });
            self.contour_index += 1;
        }
        self.current = to;
    }
}

impl OutlineBuilder for OutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = [x as f64, y as f64];
        self.current = self.start;
        self.contour_index = 0;
        self.in_contour = true;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.push_line([x as f64, y as f64]);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.current;
        let p1 = [x1 as f64, y1 as f64];
        let p2 = [x as f64, y as f64];
        for i in 1..=4 {
            let t = i as f64 / 4.0;
            let u = 1.0 - t;
            let pt = [
                u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1],
            ];
            self.push_line(pt);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.current;
        let p1 = [x1 as f64, y1 as f64];
        let p2 = [x2 as f64, y2 as f64];
        let p3 = [x as f64, y as f64];
        for i in 1..=4 {
            let t = i as f64 / 4.0;
            let u = 1.0 - t;
            let pt = [
                u * u * u * p0[0]
                    + 3.0 * u * u * t * p1[0]
                    + 3.0 * u * t * t * p2[0]
                    + t * t * t * p3[0],
                u * u * u * p0[1]
                    + 3.0 * u * u * t * p1[1]
                    + 3.0 * u * t * t * p2[1]
                    + t * t * t * p3[1],
            ];
            self.push_line(pt);
        }
    }

    fn close(&mut self) {
        if self.in_contour {
            self.push_line(self.start);
            self.contour += 1;
            self.in_contour = false;
        }
    }
}

/// Returns `true` when two segments properly cross in their open interiors
/// (ignoring shared vertices/endpoints and contour start/end closure).
fn proper_interior_crossing(s1: Segment, s2: Segment, contour_len: usize) -> bool {
    if s1.contour == s2.contour {
        let diff = s1.index.abs_diff(s2.index);
        if diff <= 1 || (contour_len > 1 && diff + 1 == contour_len) {
            return false;
        }
    }
    let dx1 = s1.b[0] - s1.a[0];
    let dy1 = s1.b[1] - s1.a[1];
    let dx2 = s2.b[0] - s2.a[0];
    let dy2 = s2.b[1] - s2.a[1];
    let denom = dx1 * dy2 - dy1 * dx2;
    if denom.abs() <= 1e-9 {
        return false;
    }
    let rx = s2.a[0] - s1.a[0];
    let ry = s2.a[1] - s1.a[1];
    let t = (rx * dy2 - ry * dx2) / denom;
    let u = (rx * dy1 - ry * dx1) / denom;
    const EPS: f64 = 1e-4;
    t > EPS && t < 1.0 - EPS && u > EPS && u < 1.0 - EPS
}

fn glyph_has_overlap(face: &Face<'_>, glyph_id: GlyphId) -> bool {
    let mut collector = OutlineCollector::default();
    if face.outline_glyph(glyph_id, &mut collector).is_none() {
        return false;
    }
    let segs = &collector.segments;
    if segs.len() < 4 {
        return false;
    }
    let max_contour = segs.iter().map(|s| s.contour).max().unwrap_or(0);
    let mut contour_lens = vec![0usize; max_contour + 1];
    for s in segs {
        contour_lens[s.contour] += 1;
    }
    for i in 0..segs.len() {
        for j in (i + 1)..segs.len() {
            let clen = if segs[i].contour == segs[j].contour {
                contour_lens[segs[i].contour]
            } else {
                0
            };
            if proper_interior_crossing(segs[i], segs[j], clen) {
                return true;
            }
        }
    }
    false
}

/// Fail-closed validation of source TTF/OTF before MSDF rasterization.
pub fn check_font_source(input: &Path, face: &Face<'_>, charset: &[char]) -> Result<(), String> {
    if face.is_variable() {
        return Err(format!(
            "font {} rejected by CR-01 gate: OpenType `fvar` variable font table is unsupported; export a static font instance",
            input.display()
        ));
    }
    let mut offending = Vec::new();
    for &ch in charset {
        if let Some(glyph_id) = face.glyph_index(ch)
            && glyph_has_overlap(face, glyph_id)
        {
            offending.push(format!("{ch:?}(U+{:04X},g{})", ch as u32, glyph_id.0));
        }
    }
    if !offending.is_empty() {
        let preview: Vec<&str> = offending.iter().take(8).map(String::as_str).collect();
        return Err(format!(
            "font {} rejected by CR-01 gate: self-overlapping glyph contours in glyf/CFF table ({} offending: {})",
            input.display(),
            offending.len(),
            preview.join(", ")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_and_closing_segments_do_not_false_positive() {
        let s0 = Segment {
            contour: 0,
            index: 0,
            a: [0.0, 0.0],
            b: [10.0, 0.0],
        };
        let s1 = Segment {
            contour: 0,
            index: 1,
            a: [10.0, 0.0],
            b: [10.0, 10.0],
        };
        let s3 = Segment {
            contour: 0,
            index: 3,
            a: [0.0, 10.0],
            b: [0.0, 0.0],
        };
        assert!(!proper_interior_crossing(s0, s1, 4));
        assert!(!proper_interior_crossing(s0, s3, 4));
    }

    #[test]
    fn interior_crossing_is_rejected() {
        let s0 = Segment {
            contour: 0,
            index: 0,
            a: [0.0, 0.0],
            b: [10.0, 10.0],
        };
        let s2 = Segment {
            contour: 0,
            index: 2,
            a: [0.0, 10.0],
            b: [10.0, 0.0],
        };
        assert!(proper_interior_crossing(s0, s2, 4));
    }
}

#[cfg(test)]
#[path = "font_gate_tests.rs"]
mod extra_tests;
