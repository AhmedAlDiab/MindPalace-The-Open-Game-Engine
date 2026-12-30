//! Authored widget tree -> layout nodes.

use mp_schema::{StackDirection, WidgetDef};
use mp_ui::{UINode, UIStyle};

use super::set::WidgetSet;
use super::widgets::{SliderState, WidgetKind};

pub(super) fn build(def: &WidgetDef, cursor: &mut u16, widgets: &mut WidgetSet) -> UINode {
    let index = *cursor;
    let saturated = index == u16::MAX;
    *cursor = cursor.saturating_add(1);
    if !saturated && let Some(name) = widget_name(def) {
        widgets.register_name(name, index);
    }
    match def {
        WidgetDef::Stack(stack) => {
            if let Some(fill) = stack.fill
                && let Some(widget) = widgets.push(WidgetKind::Panel, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.card = super::widgets::CardStyle {
                    has_fill: true,
                    fill,
                    corner_radius: stack.corner_radius.unwrap_or(0.0),
                    has_border: stack.border.is_some(),
                    border: stack.border.unwrap_or([0.0; 4]),
                    border_width: stack.border_width.unwrap_or(0.0),
                    shadow_offset: stack.shadow_offset.unwrap_or([0.0; 2]),
                    shadow_feather: stack.shadow_feather.unwrap_or(0.0),
                    shadow_strength: stack.shadow_strength.unwrap_or(0.0),
                };
            }
            let mut style = match stack.direction {
                StackDirection::Column => UIStyle::column(),
                StackDirection::Row => UIStyle::row(),
            };
            style.width = stack.width;
            style.height = stack.height;
            style.padding = stack.padding;
            style.gap = stack.gap;
            style.flex_grow = stack.grow;
            let children = stack
                .children
                .iter()
                .map(|child| {
                    let mut node = build(child, cursor, widgets);
                    if matches!(stack.direction, StackDirection::Row)
                        && matches!(
                            child,
                            WidgetDef::Text(_)
                                | WidgetDef::Button(_)
                                | WidgetDef::Toggle(_)
                                | WidgetDef::Slider(_)
                                | WidgetDef::ProgressBar(_)
                                | WidgetDef::Gauge(_)
                                | WidgetDef::Badge(_)
                                | WidgetDef::RadialDial(_)
                        )
                        && node.style.width.is_none()
                        && node.style.flex_grow == 0.
                    {
                        node.style.flex_grow = 1.;
                    }
                    node
                })
                .collect();
            UINode::with_children(style, children)
        }
        WidgetDef::Text(text) => {
            widgets.push_sized_wrapped_text(index, &text.text, Some(text.size), text.wrap);
            let mut style =
                UIStyle::sized(text.width.unwrap_or(0.0), text.height.unwrap_or(text.size));
            style.width = text.width;
            UINode::new(style)
        }
        WidgetDef::Button(button) => {
            let label = widgets.authored_label(&button.label);
            if let Some(widget) = widgets.push(WidgetKind::Button, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.button.disabled = button.disabled;
                slot.label = label;
                if let Some(sprite) = &button.icon {
                    slot.image.sprite.set(sprite);
                    if let Some(atlas) = &button.icon_atlas {
                        slot.image.atlas.set(atlas);
                    }
                    if let Some(tint) = button.icon_tint {
                        slot.image.tint = tint;
                    }
                    slot.button.icon_size = button.icon_size.unwrap_or(0.0);
                }
            }
            let mut style =
                UIStyle::sized(button.width.unwrap_or(0.0), button.height.unwrap_or(96.0));
            style.width = button.width;
            UINode::new(style)
        }
        WidgetDef::Toggle(toggle) => {
            let label = widgets.authored_label(&toggle.label);
            if let Some(widget) = widgets.push(WidgetKind::Toggle, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.toggle.on = toggle.on;
                slot.label = label;
            }
            let mut style =
                UIStyle::sized(toggle.width.unwrap_or(0.0), toggle.height.unwrap_or(96.0));
            style.width = toggle.width;
            UINode::new(style)
        }
        WidgetDef::Slider(slider) => {
            if let Some(widget) = widgets.push(WidgetKind::Slider, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                let state = SliderState {
                    value: slider.value,
                    min: slider.min,
                    max: slider.max,
                    detents: slider.detents,
                };
                slot.slider = SliderState {
                    value: state.snap(state.value),
                    ..state
                };
            }
            let mut style =
                UIStyle::sized(slider.width.unwrap_or(0.0), slider.height.unwrap_or(64.0));
            style.width = slider.width;
            UINode::new(style)
        }
        WidgetDef::Scroll(scroll) => {
            if let Some(widget) = widgets.push(WidgetKind::ScrollContainer, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.scroll.max_offset = scroll.max_offset;
            }
            let mut style = UIStyle::column();
            style.height = scroll.height;
            style.width = scroll.width;
            let children = scroll
                .children
                .iter()
                .map(|child| build(child, cursor, widgets))
                .collect();
            UINode::with_children(style, children)
        }
        WidgetDef::Image(image) => {
            if let Some(widget) = widgets.push(WidgetKind::Image, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.image.sprite.set(&image.sprite);
                if let Some(atlas) = &image.atlas {
                    slot.image.atlas.set(atlas);
                }
                if let Some(tint) = image.tint {
                    slot.image.tint = tint;
                }
            }
            // Size 0 means "use the frame size", applied when the tree is
            // resolved against the app's atlases (`ui_tree_for`).
            UINode::new(UIStyle::sized(
                image.width.unwrap_or(0.0),
                image.height.unwrap_or(0.0),
            ))
        }
        WidgetDef::Modal(modal) => {
            let depth = widgets.modal_stack_mut().len();
            widgets.push(WidgetKind::Modal, index);
            let children = modal
                .children
                .iter()
                .map(|child| build(child, cursor, widgets))
                .collect();
            if !modal.open {
                while widgets.modal_stack_mut().len() > depth {
                    widgets.modal_stack_mut().pop();
                }
            }
            UINode::with_children(UIStyle::column(), children)
        }
        WidgetDef::ProgressBar(def) => {
            if let Some(widget) = widgets.push(WidgetKind::ProgressBar, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                let state = SliderState {
                    value: def.value,
                    min: def.min,
                    max: def.max,
                    detents: 0,
                };
                slot.slider = SliderState {
                    value: state.snap(state.value),
                    ..state
                };
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(28.0));
            style.width = def.width;
            UINode::new(style)
        }
        WidgetDef::Gauge(def) => {
            if let Some(widget) = widgets.push(WidgetKind::Gauge, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                let state = SliderState {
                    value: def.value,
                    min: def.min,
                    max: def.max,
                    detents: 0,
                };
                slot.slider = SliderState {
                    value: state.snap(state.value),
                    ..state
                };
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(120.0));
            style.width = def.width;
            UINode::new(style)
        }
        WidgetDef::Badge(def) => {
            let label = widgets.authored_label(&def.label);
            if let Some(widget) = widgets.push(WidgetKind::Badge, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.label = label;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(32.0));
            style.width = def.width;
            UINode::new(style)
        }
        WidgetDef::GridLayout(grid) => {
            if let Some(fill) = grid.fill
                && let Some(widget) = widgets.push(WidgetKind::Panel, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.card = super::widgets::CardStyle {
                    has_fill: true,
                    fill,
                    corner_radius: grid.corner_radius.unwrap_or(0.0),
                    has_border: grid.border.is_some(),
                    border: grid.border.unwrap_or([0.0; 4]),
                    border_width: grid.border_width.unwrap_or(0.0),
                    shadow_offset: grid.shadow_offset.unwrap_or([0.0; 2]),
                    shadow_feather: grid.shadow_feather.unwrap_or(0.0),
                    shadow_strength: grid.shadow_strength.unwrap_or(0.0),
                };
            }
            let mut style = UIStyle::column();
            style.width = grid.width;
            style.height = grid.height;
            style.padding = grid.padding;
            style.gap = grid.gap;
            style.flex_grow = grid.grow;
            let columns = grid.columns.max(1) as usize;
            let mut rows = Vec::new();
            for chunk in grid.children.chunks(columns) {
                *cursor = cursor.saturating_add(1);
                let mut row_style = UIStyle::row();
                row_style.gap = grid.gap;
                let row_children = chunk
                    .iter()
                    .map(|child| {
                        let mut node = build(child, cursor, widgets);
                        if node.style.width.is_none() && node.style.flex_grow == 0.0 {
                            node.style.flex_grow = 1.0;
                        }
                        node
                    })
                    .collect();
                rows.push(UINode::with_children(row_style, row_children));
            }
            UINode::with_children(style, rows)
        }
        WidgetDef::RadialDial(def) => {
            if let Some(widget) = widgets.push(WidgetKind::RadialDial, index)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                let state = SliderState {
                    value: def.value,
                    min: def.min,
                    max: def.max,
                    detents: def.detents,
                };
                slot.slider = SliderState {
                    value: state.snap(state.value),
                    ..state
                };
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(160.0));
            style.width = def.width;
            UINode::new(style)
        }
    }
}

fn widget_name(def: &WidgetDef) -> Option<&str> {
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
