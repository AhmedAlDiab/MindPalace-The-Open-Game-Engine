//! M7 MSDF text layout options, metrics, measuring and shrink-to-fit.
//!
//! `layout_text_opts_into` (in `font_emit`) extends the legacy
//! `layout_text_into` with bounded layouts for UI labels: multi-line word
//! wrap with a character-break fallback, `...` truncation and automatic
//! shrink-to-fit. Measuring/emitting pass over the source `&str` only — no
//! heap allocation beyond the caller's output vector.

use mp_schema::TextAlign;
use mp_schema::assets::MsdfFontMeta;

use crate::font::glyph_for;

/// Bounds for one text block. `None` maxes mean unbounded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayoutOptions {
    /// Maximum width.
    pub max_width: Option<f32>,
    /// Maximum height.
    pub max_height: Option<f32>,
    /// Align.
    pub align: TextAlign,
    /// Word-wrap at `max_width` (character-break fallback for words wider
    /// than a whole line). `false` keeps one logical line per `\n`.
    pub wrap: bool,
    /// Append `...` when content is truncated.
    pub ellipsis: bool,
    /// Smallest shrink-to-fit factor relative to `size_px` (`<= 0` means 0.5).
    pub min_scale: f32,
}

impl Default for TextLayoutOptions {
    fn default() -> Self {
        Self {
            max_width: None,
            max_height: None,
            align: TextAlign::Left,
            wrap: true,
            ellipsis: true,
            min_scale: 0.5,
        }
    }
}

/// What a layout pass produced — compact enough for `--json` diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextLayoutMetrics {
    /// `[x, y, width, height]` union of emitted glyph rects (canvas px).
    pub bounds: [f32; 4],
    /// Line count.
    pub line_count: u32,
    /// Effective size factor applied by shrink-to-fit (`1.0` = untouched).
    pub applied_scale: f32,
    /// Content was dropped (height cap or ellipsis truncation).
    pub truncated: bool,
    /// A line still exceeds `max_width` at `min_scale`.
    pub overflowed: bool,
}

pub(crate) fn advance_of(meta: &MsdfFontMeta, ch: char, scale: f32, size_px: f32) -> f32 {
    glyph_for(meta, ch)
        .map(|glyph| glyph.advance * scale)
        .unwrap_or(size_px * 0.25)
}

pub(crate) fn text_width(meta: &MsdfFontMeta, text: &str, scale: f32, size_px: f32) -> f32 {
    text.chars()
        .map(|ch| advance_of(meta, ch, scale, size_px))
        .sum()
}

pub(crate) struct Facts {
    pub widest: f32,
    pub lines: u32,
}

/// Simulate wrapping at `scale` without emitting; feeds shrink-to-fit.
pub(crate) fn measure(
    meta: &MsdfFontMeta,
    text: &str,
    scale: f32,
    size_px: f32,
    opts: &TextLayoutOptions,
) -> Facts {
    let mut facts = Facts {
        widest: 0.0,
        lines: 0,
    };
    for segment in text.split('\n') {
        facts.lines += 1;
        let Some(max_width) = opts.max_width.filter(|_| opts.wrap) else {
            facts.widest = facts.widest.max(text_width(meta, segment, scale, size_px));
            continue;
        };
        let space = advance_of(meta, ' ', scale, size_px);
        let mut cur = 0.0f32;
        let mut first = true;
        for word in segment.split(' ') {
            let ww = text_width(meta, word, scale, size_px);
            let sep = if first { 0.0 } else { space };
            if cur + sep + ww <= max_width {
                cur += sep + ww;
            } else {
                if cur > 0.0 {
                    facts.widest = facts.widest.max(cur);
                    facts.lines += 1;
                }
                if ww <= max_width {
                    cur = ww;
                } else {
                    let mut chunk = 0.0f32;
                    for ch in word.chars() {
                        let adv = advance_of(meta, ch, scale, size_px);
                        if chunk > 0.0 && chunk + adv > max_width {
                            facts.widest = facts.widest.max(chunk);
                            facts.lines += 1;
                            chunk = adv;
                        } else {
                            chunk += adv;
                        }
                    }
                    facts.widest = facts.widest.max(chunk);
                    cur = chunk;
                }
            }
            first = false;
        }
        facts.widest = facts.widest.max(cur);
    }
    facts
}

pub(crate) fn fit_scale(
    meta: &MsdfFontMeta,
    text: &str,
    base_scale: f32,
    size_px: f32,
    opts: &TextLayoutOptions,
) -> f32 {
    let min_scale = if opts.min_scale <= 0.0 {
        0.5
    } else {
        opts.min_scale.clamp(0.01, 1.0)
    };
    let floor = base_scale * min_scale;
    // Single-line text (labels) shrinks to fit unwrapped before wrapping or
    // ellipsizing; multi-line text wraps first and shrinks only for height.
    let single_line = !text.contains('\n');
    let mut scale = base_scale;
    for _ in 0..6 {
        let facts = measure(meta, text, scale, size_px, opts);
        let basis = if single_line {
            text.split('\n')
                .map(|segment| text_width(meta, segment, scale, size_px))
                .fold(0.0f32, f32::max)
        } else {
            facts.widest
        };
        let mut want = scale;
        if let Some(max_width) = opts.max_width
            && basis > max_width
            && basis > 0.0
        {
            want = want.min(scale * max_width / basis);
        }
        if let Some(max_height) = opts.max_height {
            let total_h = facts.lines as f32 * meta.line_height.max(0.0) * scale;
            if total_h > max_height && total_h > 0.0 {
                want = want.min(scale * max_height / total_h);
            }
        }
        want = want.clamp(floor, base_scale);
        if (want - scale).abs() < 1e-4 {
            scale = want;
            break;
        }
        scale = want;
        if scale <= floor {
            break;
        }
    }
    scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_glyph_advance_scales_linearly_with_size_px() {
        let meta = MsdfFontMeta {
            version: 1,
            image: "font.msdf.rgba".to_owned(),
            width: 16,
            height: 16,
            size: 32.0,
            px_range: 4.0,
            line_height: 32.0,
            glyphs: Default::default(),
        };
        let a = advance_of(&meta, '?', 16.0 / meta.size, 16.0);
        let b = advance_of(&meta, '?', 64.0 / meta.size, 64.0);
        assert_eq!(a, 4.0);
        assert_eq!(b, 16.0);
    }
}
