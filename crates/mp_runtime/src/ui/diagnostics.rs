//! Text-first UI diagnostics for `mp snap --json`.
//!
//! Computes every widget's laid-out rect plus label truncation/overflow
//! flags from the same layout passes the renderer uses, so an agent can
//! detect clipped labels or off-screen widgets in one cheap text call
//! before ever looking at a PNG.

use mp_render_2d::{QuadInstance, TextLayoutOptions, layout_text_opts_into};
use serde::Serialize;

use super::FontRef;
use super::theme::UiTheme;
use super::tree::UiTree;
use super::widgets::WidgetKind;

/// One widget's diagnostic row.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UiWidgetDiag {
    /// Positional index in `UiTree::widgets()` (layout order), **not** a
    /// stable string id: inserting or reordering widgets shifts it. Diff rows
    /// across edits by `kind` + `rect`, or by walking the scene `ui` tree.
    pub widget: u16,
    pub kind: &'static str,
    /// `[x, y, width, height]` in canvas px (scroll offset applied).
    pub rect: [f32; 4],
    pub truncated: bool,
    pub overflowed: bool,
    pub out_of_bounds: bool,
}

/// All widget diagnostics plus human-readable warnings (capped).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct UiDiagnostics {
    pub widgets: Vec<UiWidgetDiag>,
    pub warnings: Vec<String>,
}

/// Default number of failing widgets a summary reports.
pub const MAX_PROBLEMS: usize = 8;
/// Default number of warnings a summary reports.
pub const MAX_SUMMARY_WARNINGS: usize = 4;

/// Token-lean view of a screen: counts plus the first few offenders.
///
/// `mp snap --json` prints this by default and reserves the full
/// [`UiDiagnostics::widgets`] array for `--verbose`. A 50-widget screen shrinks
/// from ~26 KB to a few hundred bytes without hiding *how many* widgets failed.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct UiSummary {
    /// Total widgets laid out.
    pub widget_count: usize,
    /// Widgets that are truncated, overflowed, or out of bounds.
    pub problem_count: usize,
    /// First [`MAX_PROBLEMS`] problems, in layout order.
    pub problems: Vec<UiWidgetDiag>,
    /// First [`MAX_SUMMARY_WARNINGS`] warnings.
    pub warnings: Vec<String>,
}

impl UiDiagnostics {
    /// Build the default summary envelope.
    pub fn summary(&self) -> UiSummary {
        self.summary_with(MAX_PROBLEMS, MAX_SUMMARY_WARNINGS)
    }

    /// Build a summary capped at `problems` and `warnings` entries.
    pub fn summary_with(&self, problems: usize, warnings: usize) -> UiSummary {
        let failing = self
            .widgets
            .iter()
            .filter(|widget| widget.truncated || widget.overflowed || widget.out_of_bounds);
        let problem_count = failing.clone().count();
        UiSummary {
            widget_count: self.widgets.len(),
            problem_count,
            problems: failing.take(problems).cloned().collect(),
            warnings: self.warnings.iter().take(warnings).cloned().collect(),
        }
    }
}

fn kind_name(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Button => "button",
        WidgetKind::Toggle => "toggle",
        WidgetKind::Slider => "slider",
        WidgetKind::ScrollContainer => "scroll",
        WidgetKind::Image => "image",
        WidgetKind::Modal => "modal",
    }
}

/// Diagnose every widget in `tree` against `canvas` size.
pub fn diagnose_ui(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
) -> UiDiagnostics {
    let mut diag = UiDiagnostics::default();
    let mut scratch: Vec<QuadInstance> = Vec::new();
    let warn = |diag: &mut UiDiagnostics, msg: String| {
        if diag.warnings.len() < 16 {
            diag.warnings.push(msg);
        }
    };
    for widget in 0..tree.widgets().len() as u16 {
        let Some(slot) = tree.widgets().slot(widget) else {
            continue;
        };
        let kind = kind_name(slot.kind);
        let rect = tree.rect(slot.node as usize).unwrap_or_default();
        let (mut truncated, mut overflowed) = (false, false);
        if let Some(font) = font {
            let label = slot.label.as_str();
            if !label.is_empty() {
                let size = (theme.font_size * theme.font_scale).max(1.0);
                let opts = TextLayoutOptions {
                    max_width: Some((rect.width - 2.0 * theme.spacing).max(1.0)),
                    max_height: Some(rect.height.max(1.0)),
                    wrap: false,
                    ellipsis: true,
                    min_scale: 0.5,
                    ..TextLayoutOptions::default()
                };
                scratch.clear();
                let m = layout_text_opts_into(
                    font.meta,
                    font.slot,
                    label,
                    [rect.center()[0], rect.y],
                    size,
                    theme.lin(theme.text),
                    0.0,
                    &opts,
                    &mut scratch,
                );
                truncated = m.truncated;
                overflowed = m.overflowed;
            }
        }
        let out_of_bounds = rect.x < -0.5
            || rect.y < -0.5
            || rect.x + rect.width > canvas[0] + 0.5
            || rect.y + rect.height > canvas[1] + 0.5;
        if truncated {
            warn(
                &mut diag,
                format!("widget {widget} ({kind}) label truncated"),
            );
        }
        if overflowed {
            warn(
                &mut diag,
                format!("widget {widget} ({kind}) label overflowed"),
            );
        }
        if out_of_bounds {
            warn(
                &mut diag,
                format!("widget {widget} ({kind}) outside canvas"),
            );
        }
        diag.widgets.push(UiWidgetDiag {
            widget,
            kind,
            rect: [rect.x, rect.y, rect.width, rect.height],
            truncated,
            overflowed,
            out_of_bounds,
        });
    }
    diag
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::SafeAreaInsets;
    use mp_schema::UiDoc;
    use mp_schema::assets::MsdfGlyph;
    use std::collections::BTreeMap;

    fn test_font() -> mp_schema::assets::MsdfFontMeta {
        let glyph = |advance: f32, w: u32, h: u32| MsdfGlyph {
            x: 0,
            y: 0,
            w,
            h,
            advance,
            offset_x: 0.0,
            offset_y: 0.0,
        };
        mp_schema::assets::MsdfFontMeta {
            version: 1,
            image: "font.rgba".into(),
            width: 128,
            height: 128,
            size: 48.0,
            px_range: 2.0,
            line_height: 48.0,
            glyphs: BTreeMap::from([
                ("A".to_string(), glyph(30.0, 20, 30)),
                (" ".to_string(), glyph(12.0, 0, 0)),
                (".".to_string(), glyph(10.0, 6, 6)),
            ]),
        }
    }

    #[test]
    fn long_label_is_flagged_truncated() {
        let doc: UiDoc = serde_json::from_str(
            r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                 "width":100,"height":48}]}}"#,
        )
        .unwrap();
        let mut tree = UiTree::from_doc(&doc);
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let meta = test_font();
        let font = FontRef {
            meta: &meta,
            slot: 1,
        };
        let diag = diagnose_ui(&tree, &UiTheme::DARK, Some(font), [200.0, 200.0]);
        assert_eq!(diag.widgets.len(), 1);
        assert_eq!(diag.widgets[0].kind, "button");
        assert!(diag.widgets[0].truncated, "diag: {:?}", diag.widgets[0]);
        assert!(!diag.warnings.is_empty());
    }

    #[test]
    fn off_canvas_widget_is_flagged() {
        let doc: UiDoc = serde_json::from_str(
            r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"Hi","width":400,"height":48}]}}"#,
        )
        .unwrap();
        let mut tree = UiTree::from_doc(&doc);
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
        assert!(diag.widgets[0].out_of_bounds, "diag: {:?}", diag.widgets[0]);
    }

    #[test]
    fn summary_caps_problems_but_counts_every_widget() {
        let children = (0..12)
            .map(|i| format!(r#"{{"type":"button","label":"B{i}","width":400,"height":48}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let doc: UiDoc = serde_json::from_str(&format!(
            r#"{{"root":{{"type":"stack","children":[{children}]}}}}"#
        ))
        .unwrap();
        let mut tree = UiTree::from_doc(&doc);
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]);
        let summary = diag.summary();
        assert_eq!(summary.widget_count, 12);
        assert_eq!(summary.problem_count, 12);
        assert_eq!(summary.problems.len(), MAX_PROBLEMS);
        assert_eq!(summary.warnings.len(), MAX_SUMMARY_WARNINGS);
    }

    #[test]
    fn clean_screen_summary_is_empty() {
        let doc: UiDoc = serde_json::from_str(
            r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"Hi","width":100,"height":48}]}}"#,
        )
        .unwrap();
        let mut tree = UiTree::from_doc(&doc);
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let summary = diagnose_ui(&tree, &UiTheme::DARK, None, [200.0, 200.0]).summary();
        assert_eq!(summary.widget_count, 1);
        assert_eq!(summary.problem_count, 0);
        assert!(summary.problems.is_empty());
    }
}
