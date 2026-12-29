//! CPU-only 3-tier perception ladder helpers (`--ascii`, `--dom`, `--crop`).

use serde::Serialize;

use crate::snap_query::SpatialBox;

/// Ascii width constant.
pub const ASCII_WIDTH: usize = 40;
/// Ascii height constant.
pub const ASCII_HEIGHT: usize = 24;

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Ascii legend entry.
pub struct AsciiLegendEntry {
    /// Symbol.
    pub symbol: String,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: String,
    /// Rectangle.
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Ascii map.
pub struct AsciiMap {
    /// Width.
    pub width: usize,
    /// Height.
    pub height: usize,
    /// Rows.
    pub rows: Vec<String>,
    /// Legend.
    pub legend: Vec<AsciiLegendEntry>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Dom node.
pub struct DomNode {
    /// Identifier.
    pub id: usize,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: String,
    /// Rectangle.
    pub rect: [f32; 4],
    /// Whether visible is enabled.
    pub visible: bool,
    /// Optional label or displayed text (omitted from JSON when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
/// Crop spec enumeration.
pub enum CropSpec {
    /// Rectangle variant.
    Rect([f32; 4]),
    /// Target variant.
    Target(String),
}

const SYMBOLS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#*%@";

/// Render visible `boxes` onto a fixed `cols x rows` ASCII grid with legend.
pub fn render_ascii(boxes: &[SpatialBox], canvas: [f32; 2], cols: usize, rows: usize) -> AsciiMap {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let cw = canvas[0].max(1.0);
    let ch = canvas[1].max(1.0);
    let mut grid = vec![vec!['.'; cols]; rows];
    let mut legend = Vec::new();
    for (idx, b) in boxes.iter().filter(|b| b.visible).enumerate() {
        let sym = SYMBOLS[idx % SYMBOLS.len()] as char;
        legend.push(AsciiLegendEntry {
            symbol: sym.to_string(),
            name: b.name.clone(),
            kind: b.kind.clone(),
            rect: b.rect,
        });
        let x0 = ((b.rect[0] / cw) * cols as f32).floor().max(0.0) as usize;
        let y0 = ((b.rect[1] / ch) * rows as f32).floor().max(0.0) as usize;
        let x1 = (((b.rect[0] + b.rect[2]) / cw) * cols as f32)
            .ceil()
            .clamp(0.0, cols as f32) as usize;
        let y1 = (((b.rect[1] + b.rect[3]) / ch) * rows as f32)
            .ceil()
            .clamp(0.0, rows as f32) as usize;
        for row in grid.iter_mut().take(y1.min(rows)).skip(y0.min(rows)) {
            for cell in row.iter_mut().take(x1.min(cols)).skip(x0.min(cols)) {
                *cell = sym;
            }
        }
    }
    let rendered = grid.into_iter().map(|r| r.into_iter().collect()).collect();
    AsciiMap {
        width: cols,
        height: rows,
        rows: rendered,
        legend,
    }
}

/// Build an indexed semantic DOM list from spatial boxes.
pub fn build_dom(boxes: &[SpatialBox]) -> Vec<DomNode> {
    boxes
        .iter()
        .enumerate()
        .map(|(id, b)| DomNode {
            id,
            name: b.name.clone(),
            kind: b.kind.clone(),
            rect: b.rect,
            visible: b.visible,
            text: b.text.clone(),
        })
        .collect()
}

/// Parse `--crop <widget|x,y,w,h>`.
pub fn parse_crop_spec(raw: &str) -> Result<CropSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("crop spec cannot be empty".to_owned());
    }
    if trimmed.contains(',') {
        let parts: Vec<&str> = trimmed.split(',').collect();
        if parts.len() != 4 {
            return Err(format!(
                "malformed crop rect `{raw}` (expected `x,y,w,h` or a target name)"
            ));
        }
        let mut vals = [0.0f32; 4];
        for (i, p) in parts.iter().enumerate() {
            vals[i] = p
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("invalid crop coordinate `{p}` in `{raw}`"))?;
        }
        if vals[2] <= 0.0 || vals[3] <= 0.0 {
            return Err(format!("crop rect `{raw}` must have positive width/height"));
        }
        return Ok(CropSpec::Rect(vals));
    }
    Ok(CropSpec::Target(trimmed.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_grid_is_40x24_and_omits_hidden_items() {
        let boxes = vec![
            SpatialBox {
                name: "play".into(),
                kind: "button".into(),
                rect: [0.0, 0.0, 200.0, 200.0],
                visible: true,
                text: Some("Play".into()),
            },
            SpatialBox {
                name: "hidden".into(),
                kind: "button".into(),
                rect: [200.0, 200.0, 100.0, 100.0],
                visible: false,
                text: None,
            },
        ];
        let map = render_ascii(&boxes, [400.0, 400.0], ASCII_WIDTH, ASCII_HEIGHT);
        assert_eq!(map.width, 40);
        assert_eq!(map.height, 24);
        assert_eq!(map.rows.len(), 24);
        assert!(map.rows.iter().all(|r| r.len() == 40));
        assert_eq!(map.legend.len(), 1);
        assert_eq!(map.legend[0].name, "play");
        assert!(map.rows[0].starts_with('A'));
    }

    #[test]
    fn parse_crop_spec_handles_rect_and_name() {
        assert_eq!(
            parse_crop_spec("10, 20, 30, 40").unwrap(),
            CropSpec::Rect([10.0, 20.0, 30.0, 40.0])
        );
        assert_eq!(
            parse_crop_spec("play_btn").unwrap(),
            CropSpec::Target("play_btn".into())
        );
        assert!(parse_crop_spec("1,2,0,4").is_err());
        assert!(parse_crop_spec("1,2,3").is_err());
        assert!(parse_crop_spec("  ").is_err());
    }
}
