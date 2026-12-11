//! Emission pass for `layout_text_opts_into` (options/measuring live in
//! `font_layout`). Stateful single pass over `&str` slices; see that module
//! for the wrapping/truncation rules.

use mp_schema::TextAlign;
use mp_schema::assets::MsdfFontMeta;

use crate::font_layout::{TextLayoutMetrics, TextLayoutOptions, advance_of, fit_scale, text_width};
use crate::quad::QuadInstance;
use crate::{glyph_for, glyph_uv};

fn align_line(out: &mut [QuadInstance], line_start: usize, line_width: f32, align: TextAlign) {
    let shift = match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => -line_width * 0.5,
        TextAlign::Right => -line_width,
    };
    for quad in &mut out[line_start..] {
        quad.model_matrix[12] += shift;
    }
}

struct Emitter<'a> {
    meta: &'a MsdfFontMeta,
    atlas_id: u32,
    origin: [f32; 2],
    color: [f32; 4],
    z_layer: f32,
    opts: &'a TextLayoutOptions,
    scale: f32,
    size_px: f32,
    line_height: f32,
    bounds: [f32; 4],
    have_bounds: bool,
    line_index: u32,
    line_start: usize,
    line_width: f32,
    pen_x: f32,
    ellipsis_width: f32,
    ellipsis_prefix: (usize, f32),
    truncated: bool,
    stopped: bool,
}

impl<'a> Emitter<'a> {
    fn advance(&self, ch: char) -> f32 {
        advance_of(self.meta, ch, self.scale, self.size_px)
    }

    fn emit_char(&mut self, out: &mut Vec<QuadInstance>, ch: char) {
        let adv = self.advance(ch);
        let next_width = self.line_width + adv;
        if let Some(glyph) = glyph_for(self.meta, ch)
            && glyph.w > 0
            && glyph.h > 0
        {
            let w = glyph.w as f32 * self.scale;
            let h = glyph.h as f32 * self.scale;
            let center = [
                self.pen_x + (glyph.offset_x + glyph.w as f32 * 0.5) * self.scale,
                self.origin[1]
                    + self.line_index as f32 * self.line_height
                    + (glyph.offset_y + glyph.h as f32 * 0.5) * self.scale,
            ];
            // Remember the last prefix that can fit before the dots, including
            // spaces and non-drawing glyphs in its advance. With only a height
            // cap, remember the prefix one drawable glyph shorter instead.
            if self.opts.ellipsis {
                match self.opts.max_width {
                    Some(limit) if next_width + self.ellipsis_width <= limit => {
                        self.ellipsis_prefix = (out.len() + 1, next_width);
                    }
                    None => self.ellipsis_prefix = (out.len(), self.line_width),
                    _ => {}
                }
            }
            out.push(QuadInstance::msdf(
                center,
                [w, h],
                0.0,
                glyph_uv(self.meta, glyph),
                self.color,
                self.atlas_id,
                self.meta.px_range,
                self.z_layer,
            ));
        }
        self.pen_x += adv;
        self.line_width = next_width;
    }

    fn grow_bounds(&mut self, out: &[QuadInstance]) {
        for quad in &out[self.line_start..] {
            let cx = quad.model_matrix[12];
            let cy = quad.model_matrix[13];
            let hx = (quad.model_matrix[0].powi(2) + quad.model_matrix[1].powi(2)).sqrt();
            let hy = (quad.model_matrix[4].powi(2) + quad.model_matrix[5].powi(2)).sqrt();
            let (x0, y0, x1, y1) = (cx - hx, cy - hy, cx + hx, cy + hy);
            if !self.have_bounds {
                self.bounds = [x0, y0, x1 - x0, y1 - y0];
                self.have_bounds = true;
            } else {
                let nx0 = self.bounds[0].min(x0);
                let ny0 = self.bounds[1].min(y0);
                let nx1 = (self.bounds[0] + self.bounds[2]).max(x1);
                let ny1 = (self.bounds[1] + self.bounds[3]).max(y1);
                self.bounds = [nx0, ny0, nx1 - nx0, ny1 - ny0];
            }
        }
    }

    /// Finish the current line. When `truncate`, trim glyphs and append
    /// `...` first (only when `opts.ellipsis`).
    fn finish_line(&mut self, out: &mut Vec<QuadInstance>, truncate: bool) {
        if truncate && self.opts.ellipsis {
            if !self
                .opts
                .max_width
                .is_some_and(|limit| self.line_width + self.ellipsis_width <= limit)
            {
                let (len, width) = self.ellipsis_prefix;
                out.truncate(len);
                self.line_width = width;
            }
            self.pen_x = self.origin[0] + self.line_width;
            for _ in 0..3 {
                self.emit_char(out, '.');
            }
        }
        align_line(out, self.line_start, self.line_width, self.opts.align);
        self.grow_bounds(out);
    }

    fn next_line_fits(&self) -> bool {
        self.opts
            .max_height
            .is_none_or(|mh| (self.line_index + 2) as f32 * self.line_height <= mh + 1e-4)
    }

    /// End the current line, start the next. False when the height cap
    /// stops layout (current line already ellipsis-finished).
    fn advance_line(&mut self, out: &mut Vec<QuadInstance>) -> bool {
        if self.next_line_fits() {
            self.finish_line(out, false);
            self.line_index += 1;
            self.line_start = out.len();
            self.line_width = 0.0;
            self.ellipsis_prefix = (self.line_start, 0.0);
            self.pen_x = self.origin[0];
            true
        } else {
            self.finish_line(out, true);
            self.truncated = true;
            self.stopped = true;
            false
        }
    }

    fn emit_word(&mut self, out: &mut Vec<QuadInstance>, word: &str) {
        for ch in word.chars() {
            if let Some(mw) = self.opts.max_width.filter(|_| self.opts.wrap)
                && self.line_width > 0.0
                && self.line_width + self.advance(ch) > mw
                && !self.advance_line(out)
            {
                return;
            }
            self.emit_char(out, ch);
            if self.stopped {
                return;
            }
        }
    }
}

/// Lay out `text` with wrap/ellipsis/auto-fit, appending glyphs to `out`.
#[allow(clippy::too_many_arguments)]
pub fn layout_text_opts_into(
    meta: &MsdfFontMeta,
    atlas_id: u32,
    text: &str,
    origin: [f32; 2],
    size_px: f32,
    color: [f32; 4],
    z_layer: f32,
    opts: &TextLayoutOptions,
    out: &mut Vec<QuadInstance>,
) -> TextLayoutMetrics {
    let base_scale = size_px.max(0.0001) / meta.size.max(0.0001);
    let scale = fit_scale(meta, text, base_scale, size_px, opts);
    let applied = if base_scale > 0.0 {
        scale / base_scale
    } else {
        1.0
    };
    if text.is_empty() {
        return TextLayoutMetrics {
            applied_scale: applied,
            ..TextLayoutMetrics::default()
        };
    }
    let mut em = Emitter {
        meta,
        atlas_id,
        origin,
        color,
        z_layer,
        opts,
        scale,
        size_px,
        line_height: meta.line_height.max(0.0) * scale,
        bounds: [0.0; 4],
        have_bounds: false,
        line_index: 0,
        line_start: out.len(),
        line_width: 0.0,
        pen_x: origin[0],
        ellipsis_width: 3.0 * advance_of(meta, '.', scale, size_px),
        ellipsis_prefix: (out.len(), 0.0),
        truncated: false,
        stopped: false,
    };
    let space_adv = em.advance(' ');
    'outer: for (seg_i, segment) in text.split('\n').enumerate() {
        if seg_i > 0 && !em.advance_line(out) {
            break 'outer;
        }
        for (word_i, word) in segment.split(' ').enumerate() {
            let ww = text_width(meta, word, scale, size_px);
            let sep = if word_i == 0 || em.line_width <= 0.0 {
                0.0
            } else {
                space_adv
            };
            if opts.wrap
                && opts
                    .max_width
                    .is_some_and(|mw| em.line_width > 0.0 && em.line_width + sep + ww > mw)
            {
                if !em.advance_line(out) {
                    break 'outer;
                }
            } else if sep > 0.0 {
                em.pen_x += sep;
                em.line_width += sep;
            }
            em.emit_word(out, word);
            if em.stopped {
                break 'outer;
            }
        }
    }
    let mut overflowed = false;
    if !em.stopped {
        let width_overflow = opts.max_width.is_some_and(|mw| em.line_width > mw + 1e-4);
        em.finish_line(out, width_overflow && opts.ellipsis);
        if width_overflow {
            overflowed = true;
            if opts.ellipsis {
                em.truncated = true;
            }
        }
    }
    if opts.max_width.is_some_and(|mw| em.bounds[2] > mw + 1e-4) {
        overflowed = true;
    }
    TextLayoutMetrics {
        bounds: em.bounds,
        line_count: em.line_index + 1,
        applied_scale: applied,
        truncated: em.truncated,
        overflowed,
    }
}
