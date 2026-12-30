//! Zero-allocation word-aware MSDF line wrapping and bounds measurement.
//!
//! Splits logical lines on `\r\n`, `\n`, and `\r`, wraps at whitespace
//! boundaries first so labels such as `"PANTRY CAP"` break between words, and
//! falls back to character breaking only when a single token exceeds
//! `max_width`.

use mp_schema::assets::MsdfFontMeta;

use crate::font::glyph_for;

/// Advance width in pixels for one character at `scale`.
#[inline]
pub(crate) fn char_advance(meta: &MsdfFontMeta, ch: char, scale: f32, size_px: f32) -> f32 {
    glyph_for(meta, ch)
        .map(|glyph| glyph.advance * scale)
        .unwrap_or_else(|| size_px * 0.25)
}

/// Horizontal advance width of a token slice at `scale`.
#[inline]
pub(crate) fn token_advance(meta: &MsdfFontMeta, text: &str, scale: f32, size_px: f32) -> f32 {
    text.chars()
        .map(|ch| char_advance(meta, ch, scale, size_px))
        .sum()
}

/// Iterator over logical lines split on `\r\n`, `\n`, or `\r`.
pub(crate) struct LogicalLines<'a> {
    rest: &'a str,
    done: bool,
}

impl<'a> LogicalLines<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            done: false,
        }
    }
}

impl<'a> Iterator for LogicalLines<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let bytes = self.rest.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                let line = &self.rest[..idx];
                self.rest = &self.rest[idx + 1..];
                return Some(line);
            }
            if b == b'\r' {
                let line = &self.rest[..idx];
                let skip = if bytes.get(idx + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                self.rest = &self.rest[idx + skip..];
                return Some(line);
            }
        }
        self.done = true;
        Some(self.rest)
    }
}

/// Walk `text` with word-aware wrapping, invoking `on_char(state, ch, x, y, adv)`
/// for every laid-out character and `on_line_end(state, line_width)` after each
/// line. Returns `[max_line_width, line_count * line_height]`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_wrapped<S, FChar, FLine>(
    meta: &MsdfFontMeta,
    text: &str,
    origin: [f32; 2],
    size_px: f32,
    max_width: Option<f32>,
    state: &mut S,
    mut on_char: FChar,
    mut on_line_end: FLine,
) -> [f32; 2]
where
    FChar: FnMut(&mut S, char, f32, f32, f32),
    FLine: FnMut(&mut S, f32),
{
    let scale = size_px.max(0.0001) / meta.size.max(0.0001);
    let line_height = meta.line_height.max(0.0) * scale;
    let start_x = origin[0];
    let mut pen_y = origin[1];
    let mut max_line: f32 = 0.0;
    let mut line_count: u32 = 0;

    for line in LogicalLines::new(text) {
        line_count += 1;
        let mut pen_x = start_x;
        let Some(max_w) = max_width else {
            for ch in line.chars() {
                let adv = char_advance(meta, ch, scale, size_px);
                on_char(state, ch, pen_x, pen_y, adv);
                pen_x += adv;
            }
            let width = pen_x - start_x;
            max_line = max_line.max(width);
            on_line_end(state, width);
            pen_y += line_height;
            continue;
        };

        let mut rest = line;
        let mut pending_ws: &str = "";
        let mut pending_ws_w: f32 = 0.0;

        while !rest.is_empty() {
            // Collect leading whitespace run.
            let ws_end = rest
                .char_indices()
                .find(|(_, c)| !c.is_whitespace())
                .map_or(rest.len(), |(i, _)| i);
            if ws_end > 0 {
                let ws = &rest[..ws_end];
                rest = &rest[ws_end..];
                pending_ws = ws;
                pending_ws_w = token_advance(meta, ws, scale, size_px);
                continue;
            }

            // Collect next non-whitespace word token.
            let word_end = rest
                .char_indices()
                .find(|(_, c)| c.is_whitespace())
                .map_or(rest.len(), |(i, _)| i);
            let word = &rest[..word_end];
            rest = &rest[word_end..];
            let word_w = token_advance(meta, word, scale, size_px);
            let line_w = pen_x - start_x;

            if line_w == 0.0 {
                if !pending_ws.is_empty() && pending_ws_w + word_w <= max_w {
                    for ch in pending_ws.chars() {
                        let adv = char_advance(meta, ch, scale, size_px);
                        on_char(state, ch, pen_x, pen_y, adv);
                        pen_x += adv;
                    }
                }
                pending_ws = "";
                pending_ws_w = 0.0;
            } else if line_w + pending_ws_w + word_w <= max_w {
                for ch in pending_ws.chars() {
                    let adv = char_advance(meta, ch, scale, size_px);
                    on_char(state, ch, pen_x, pen_y, adv);
                    pen_x += adv;
                }
                pending_ws = "";
                pending_ws_w = 0.0;
            } else {
                // Wrap BEFORE the word, dropping inter-word whitespace.
                max_line = max_line.max(line_w);
                on_line_end(state, line_w);
                pen_x = start_x;
                pen_y += line_height;
                line_count += 1;
                pending_ws = "";
                pending_ws_w = 0.0;
            }

            // Emit the word, falling back to char-breaking only if the token
            // itself exceeds `max_w`.
            if word_w <= max_w || pen_x - start_x == 0.0 && word.chars().count() <= 1 {
                for ch in word.chars() {
                    let adv = char_advance(meta, ch, scale, size_px);
                    on_char(state, ch, pen_x, pen_y, adv);
                    pen_x += adv;
                }
            } else {
                for ch in word.chars() {
                    let adv = char_advance(meta, ch, scale, size_px);
                    let cur_w = pen_x - start_x;
                    if cur_w > 0.0 && cur_w + adv > max_w {
                        max_line = max_line.max(cur_w);
                        on_line_end(state, cur_w);
                        pen_x = start_x;
                        pen_y += line_height;
                        line_count += 1;
                    }
                    on_char(state, ch, pen_x, pen_y, adv);
                    pen_x += adv;
                }
            }
        }

        let width = pen_x - start_x;
        max_line = max_line.max(width);
        on_line_end(state, width);
        pen_y += line_height;
    }

    [max_line, line_count.max(1) as f32 * line_height]
}
