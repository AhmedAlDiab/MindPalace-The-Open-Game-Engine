//! Naming, slider, and card-style helpers for `ui::build`.

use mp_schema::WidgetDef;

use super::super::set::WidgetSet;
use super::super::widgets::{CardStyle, SliderState, WidgetKind};

pub(super) fn push_named(
    widgets: &mut WidgetSet,
    kind: WidgetKind,
    index: u16,
    name: Option<&str>,
) -> Option<u16> {
    let widget = widgets.push(kind, index)?;
    if let Some(name) = name
        && let Some(slot) = widgets.slot_mut(widget)
    {
        slot.name.set(name);
    }
    Some(widget)
}

pub(super) fn snapped_slider(value: f32, min: f32, max: f32, detents: u16) -> SliderState {
    let state = SliderState {
        value,
        min,
        max,
        detents,
    };
    SliderState {
        value: state.snap(state.value),
        ..state
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn card_style(
    fill: [f32; 4],
    corner_radius: Option<f32>,
    border: Option<[f32; 4]>,
    border_width: Option<f32>,
    shadow_offset: Option<[f32; 2]>,
    shadow_feather: Option<f32>,
    shadow_strength: Option<f32>,
) -> CardStyle {
    CardStyle {
        has_fill: true,
        fill,
        corner_radius: corner_radius.unwrap_or(0.0),
        has_border: border.is_some(),
        border: border.unwrap_or([0.0; 4]),
        border_width: border_width.unwrap_or(0.0),
        shadow_offset: shadow_offset.unwrap_or([0.0; 2]),
        shadow_feather,
        shadow_strength: shadow_strength.unwrap_or(0.0),
    }
}

pub(super) fn widget_name(def: &WidgetDef) -> Option<&str> {
    match def {
        WidgetDef::Stack(d) => d.name.as_deref(),
        WidgetDef::Text(d) => d.name.as_deref(),
        WidgetDef::Button(d) => d.name.as_deref(),
        WidgetDef::Toggle(d) => d.name.as_deref(),
        WidgetDef::Slider(d) => d.name.as_deref(),
        WidgetDef::Scroll(d) => d.name.as_deref(),
        WidgetDef::Image(d) => d.name.as_deref(),
        WidgetDef::Modal(d) => d.name.as_deref(),
        WidgetDef::ProgressBar(d) | WidgetDef::Gauge(d) => d.name.as_deref(),
        WidgetDef::Badge(d) => d.name.as_deref(),
        WidgetDef::GridLayout(d) => d.name.as_deref(),
        WidgetDef::RadialDial(d) => d.name.as_deref(),
    }
}
