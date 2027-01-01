//! Text-first UI diagnostics for `mp snap --json`.
//!
//! Computes every widget's laid-out rect plus label truncation/overflow
//! flags from the same layout passes the renderer uses, so an agent can
//! detect clipped labels or off-screen widgets in one cheap text call
//! before ever looking at a PNG.

use mp_render_2d::{QuadInstance, TextLayoutOptions, layout_text_opts_into};
use serde::Serialize;

use super::FontRef;
use super::format::format_compact_into;
use super::theme::UiTheme;
use super::tree::UiTree;
use super::widgets::{LabelBuf, MAX_WIDGET_EVENTS, MAX_WIDGETS, WidgetKind};

/// One widget's diagnostic row.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UiWidgetDiag {
    /// Positional index in `UiTree::widgets()` (layout order), **not** a
    /// stable string id: inserting or reordering widgets shifts it. Diff rows
    /// across edits by `kind` + `rect`, or by walking the scene `ui` tree.
    pub widget: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
    /// Kind.
    pub kind: &'static str,
    /// `[x, y, width, height]` in canvas px (scroll offset applied).
    pub rect: [f32; 4],
    /// Whether truncated is enabled.
    pub truncated: bool,
    /// Whether overflowed is enabled.
    pub overflowed: bool,
    /// Whether out of bounds is enabled.
    pub out_of_bounds: bool,
    #[serde(skip_serializing_if = "is_false")]
    /// Whether disabled is enabled.
    pub disabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Open.
    pub open: Option<bool>,
}

/// All widget diagnostics plus human-readable warnings (capped).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct UiDiagnostics {
    #[serde(skip_serializing_if = "is_zero")]
    /// Currently drawable text entities with unresolved explicit fonts.
    pub missing_text_fonts: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Oversized runtime label writes rejected since reset or scene change.
    pub dropped_labels: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped colliders.
    pub dropped_colliders: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped anim events.
    pub dropped_anim_events: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped tweens.
    pub dropped_tweens: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped timelines.
    pub dropped_timelines: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped gesture count.
    pub dropped_gesture_count: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped mutations.
    pub dropped_mutations: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped buffered touches.
    pub dropped_buffered_touches: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped stroke events.
    pub dropped_stroke_events: u32,
    /// Widgets.
    pub widgets: Vec<UiWidgetDiag>,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped widgets.
    pub dropped_widgets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped names.
    pub dropped_names: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped pins.
    pub dropped_pins: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped events.
    pub dropped_events: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped texts.
    pub dropped_texts: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped hit targets.
    pub dropped_hit_targets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Truncated labels.
    pub truncated_labels: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Pinned widgets.
    pub pinned_widgets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Offscreen pins.
    pub offscreen_pins: usize,
    /// Warnings.
    pub warnings: Vec<String>,
    /// Labelled widgets whose label could not be measured (no font resolved).
    pub unmeasured_labels: usize,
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
    #[serde(skip_serializing_if = "is_zero")]
    /// Currently drawable text entities with unresolved explicit fonts.
    pub missing_text_fonts: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Oversized runtime label writes rejected since reset or scene change.
    pub dropped_labels: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped colliders.
    pub dropped_colliders: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped anim events.
    pub dropped_anim_events: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped tweens.
    pub dropped_tweens: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped timelines.
    pub dropped_timelines: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped gesture count.
    pub dropped_gesture_count: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped mutations.
    pub dropped_mutations: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped buffered touches.
    pub dropped_buffered_touches: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped stroke events.
    pub dropped_stroke_events: u32,
    /// Total widgets laid out.
    pub widget_count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped widgets.
    pub dropped_widgets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped names.
    pub dropped_names: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped pins.
    pub dropped_pins: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped events.
    pub dropped_events: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped texts.
    pub dropped_texts: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Dropped hit targets.
    pub dropped_hit_targets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Truncated labels.
    pub truncated_labels: u32,
    #[serde(skip_serializing_if = "is_zero")]
    /// Pinned widgets.
    pub pinned_widgets: usize,
    #[serde(skip_serializing_if = "is_zero")]
    /// Offscreen pins.
    pub offscreen_pins: usize,
    /// Widgets that are truncated, overflowed, or out of bounds.
    pub problem_count: usize,
    /// Labelled widgets with no font to measure them, so `truncated` and
    /// `overflowed` are `false` for lack of data rather than because the
    /// label fits. Non-zero means the problem counts are a lower bound.
    pub unmeasured_labels: usize,
    /// First [`MAX_PROBLEMS`] problems, in layout order.
    pub problems: Vec<UiWidgetDiag>,
    /// First [`MAX_SUMMARY_WARNINGS`] warnings.
    pub warnings: Vec<String>,
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl UiDiagnostics {
    /// Refresh runtime counters and one aggregate missing-font warning in place.
    /// Repeated enrichment never duplicates the warning; the warning cap remains 16.
    pub fn include_runtime(&mut self, app: &crate::GameApp) {
        self.dropped_colliders = app.dropped_colliders();
        self.dropped_anim_events = app.dropped_anim_events();
        self.dropped_tweens = app.dropped_tweens();
        self.dropped_timelines = app.dropped_timelines();
        self.dropped_gesture_count = app.dropped_gesture_count();
        self.dropped_mutations = app.ui_mutations().dropped();
        self.dropped_buffered_touches = app.dropped_buffered_touches();
        self.dropped_stroke_events = app.dropped_stroke_events();
        self.missing_text_fonts = app.missing_text_fonts();
        self.dropped_labels = app.dropped_labels();
        const PREFIX: &str = "unresolved text fonts: ";
        self.warnings.retain(|warning| !warning.starts_with(PREFIX));
        if self.missing_text_fonts > 0 && self.warnings.len() < 16 {
            self.warnings.push(format!(
                "{PREFIX}{} drawable text entity(s)",
                self.missing_text_fonts
            ));
        }
    }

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
            missing_text_fonts: self.missing_text_fonts,
            dropped_labels: self.dropped_labels,
            dropped_colliders: self.dropped_colliders,
            dropped_anim_events: self.dropped_anim_events,
            dropped_tweens: self.dropped_tweens,
            dropped_timelines: self.dropped_timelines,
            dropped_gesture_count: self.dropped_gesture_count,
            dropped_mutations: self.dropped_mutations,
            dropped_buffered_touches: self.dropped_buffered_touches,
            dropped_stroke_events: self.dropped_stroke_events,
            widget_count: self.widgets.len(),
            dropped_widgets: self.dropped_widgets,
            dropped_names: self.dropped_names,
            dropped_pins: self.dropped_pins,
            dropped_events: self.dropped_events,
            dropped_texts: self.dropped_texts,
            dropped_hit_targets: self.dropped_hit_targets,
            truncated_labels: self.truncated_labels,
            pinned_widgets: self.pinned_widgets,
            offscreen_pins: self.offscreen_pins,
            problem_count,
            unmeasured_labels: self.unmeasured_labels,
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
        WidgetKind::ProgressBar => "progress_bar",
        WidgetKind::Gauge => "gauge",
        WidgetKind::Badge => "badge",
        WidgetKind::RadialDial => "radial_dial",
        WidgetKind::Panel => "panel",
    }
}

fn value_label_present(slot: &super::widgets::WidgetSlot) -> bool {
    slot.show_value
        && matches!(
            slot.kind,
            WidgetKind::ProgressBar | WidgetKind::Gauge | WidgetKind::RadialDial
        )
}

/// Diagnose every widget in `tree` against `canvas` size.
pub fn diagnose_ui(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
) -> UiDiagnostics {
    let mut diag = UiDiagnostics {
        dropped_widgets: tree.widgets().dropped_widgets(),
        dropped_names: tree.widgets().dropped_names(),
        dropped_pins: tree.pins().dropped(),
        dropped_events: tree.widgets().dropped_events(),
        dropped_texts: tree.widgets().dropped_texts(),
        dropped_hit_targets: tree.hit_map().dropped(),
        truncated_labels: tree.widgets().truncated_labels(),
        pinned_widgets: tree.pins().len(),
        offscreen_pins: tree.pins().offscreen_count(),
        ..UiDiagnostics::default()
    };
    let mut scratch: Vec<QuadInstance> = Vec::new();
    let warn = |diag: &mut UiDiagnostics, msg: String| {
        if diag.warnings.len() < 16 {
            diag.warnings.push(msg);
        }
    };
    // A labelled screen with no font cannot be measured at all: say so instead
    // of returning a silent all-clear.
    if font.is_none() {
        let labelled = (0..tree.widgets().len() as u16)
            .filter_map(|widget| tree.widgets().slot(widget))
            .filter(|slot| {
                (!slot.label.is_empty() || value_label_present(slot))
                    && !tree.node_hidden(slot.node)
                    && !tree.inside_closed_modal(slot.node)
                    && !tree.pin_state(slot.node).0
            })
            .count()
            + tree
                .widgets()
                .texts()
                .iter()
                .filter(|t| {
                    !t.text.is_empty()
                        && !tree.node_hidden(t.node)
                        && !tree.inside_closed_modal(t.node)
                        && !tree.pin_state(t.node).0
                })
                .count();
        if labelled > 0 {
            diag.unmeasured_labels = labelled;
            warn(
                &mut diag,
                "text metrics unavailable: no font resolved".to_owned(),
            );
        }
    }
    let dropped = diag.dropped_widgets;
    if dropped > 0 {
        warn(
            &mut diag,
            format!("widget cap ({MAX_WIDGETS}) exceeded: {dropped} widget(s) dropped"),
        );
    }
    let dropped_events = diag.dropped_events;
    if dropped_events > 0 {
        warn(
            &mut diag,
            format!(
                "widget event cap ({MAX_WIDGET_EVENTS}) exceeded: {dropped_events} event(s) dropped"
            ),
        );
    }
    if diag.dropped_texts > 0 {
        let dropped_texts = diag.dropped_texts;
        warn(
            &mut diag,
            format!("text cap exceeded: {dropped_texts} text(s) dropped"),
        );
    }
    if diag.dropped_hit_targets > 0 {
        let dropped_hit_targets = diag.dropped_hit_targets;
        warn(
            &mut diag,
            format!(
                "hit-target cap ({}) exceeded: {dropped_hit_targets} target(s) dropped",
                super::hit::MAX_HIT_TARGETS
            ),
        );
    }
    for widget in 0..tree.widgets().len() as u16 {
        let Some(slot) = tree.widgets().slot(widget) else {
            continue;
        };
        if tree.node_hidden(slot.node) || tree.inside_closed_modal(slot.node) {
            continue;
        }
        let kind = kind_name(slot.kind);
        if slot.kind == WidgetKind::Modal && !tree.widgets().modal_is_open(widget) {
            diag.widgets.push(UiWidgetDiag {
                widget,
                name: tree.widgets().name_for_widget(widget).map(str::to_owned),
                kind,
                rect: [0.0; 4],
                truncated: false,
                overflowed: false,
                out_of_bounds: false,
                disabled: slot.disabled,
                open: Some(false),
            });
            continue;
        }
        if tree.pin_state(slot.node).0 {
            warn(&mut diag, format!("widget {widget} ({kind}) pin offscreen"));
            continue;
        }
        let rect = tree.display_rect(slot.node).unwrap_or_default();
        let (mut truncated, mut overflowed) = (false, false);
        if let Some(font) = font {
            let mut compact = LabelBuf::default();
            let label = if value_label_present(slot) {
                format_compact_into(slot.slider.value, &mut compact);
                compact.as_str()
            } else {
                slot.label.as_str()
            };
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
        if slot.kind == WidgetKind::Image && !slot.image.resolved {
            warn(
                &mut diag,
                format!(
                    "widget {widget} (image) unresolved sprite `{}`",
                    slot.image.sprite.as_str()
                ),
            );
        }
        let open = (slot.kind == WidgetKind::Modal).then(|| tree.widgets().modal_is_open(widget));
        diag.widgets.push(UiWidgetDiag {
            widget,
            name: tree.widgets().name_for_widget(widget).map(str::to_owned),
            kind,
            rect: [rect.x, rect.y, rect.width, rect.height],
            truncated,
            overflowed,
            out_of_bounds,
            disabled: slot.disabled,
            open,
        });
    }
    if let Some(font) = font {
        for text_slot in tree.widgets().texts() {
            let label = text_slot.text.as_str();
            if label.is_empty()
                || tree.node_hidden(text_slot.node)
                || tree.inside_closed_modal(text_slot.node)
            {
                continue;
            }
            if tree.pin_state(text_slot.node).0 {
                continue;
            }
            let rect = tree.display_rect(text_slot.node).unwrap_or_default();
            let size = (tree
                .widgets()
                .text_size(text_slot.node)
                .unwrap_or(theme.font_size)
                * theme.font_scale)
                .max(1.0);
            let opts = TextLayoutOptions {
                max_width: if rect.width > 0.0 {
                    Some(rect.width)
                } else {
                    None
                },
                max_height: if rect.height > 0.0 {
                    Some(rect.height)
                } else {
                    None
                },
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
                [rect.x, rect.y],
                size,
                theme.lin(theme.text),
                0.0,
                &opts,
                &mut scratch,
            );
            if m.truncated {
                warn(&mut diag, format!("text node {} truncated", text_slot.node));
            }
            if m.overflowed {
                warn(
                    &mut diag,
                    format!("text node {} overflowed", text_slot.node),
                );
            }
            if rect.x < -0.5
                || rect.y < -0.5
                || rect.x + rect.width > canvas[0] + 0.5
                || rect.y + rect.height > canvas[1] + 0.5
            {
                warn(
                    &mut diag,
                    format!("text node {} outside canvas", text_slot.node),
                );
            }
        }
    }
    diag
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
