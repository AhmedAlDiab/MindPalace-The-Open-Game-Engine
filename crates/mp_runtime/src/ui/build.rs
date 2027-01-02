//! Authored widget tree -> layout nodes.

use mp_schema::{StackDirection, WidgetDef};
use mp_ui::{Align, Justify, Position, UINode, UIStyle};

use super::set::WidgetSet;
#[path = "build_helpers.rs"]
mod helpers;

use self::helpers::{card_style, push_named, snapped_slider, widget_name};
use super::widgets::WidgetKind;

pub(super) fn build(def: &WidgetDef, cursor: &mut u16, widgets: &mut WidgetSet) -> UINode {
    let index = *cursor;
    let saturated = index == u16::MAX;
    *cursor = cursor.saturating_add(1);
    let name = widget_name(def);
    if !saturated && let Some(name) = name {
        widgets.register_name(name, index);
    }
    match def {
        WidgetDef::Stack(stack) => {
            if let Some(fill) = stack.fill
                && let Some(widget) = push_named(widgets, WidgetKind::Panel, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.card = card_style(
                    fill,
                    stack.corner_radius,
                    stack.border,
                    stack.border_width,
                    stack.shadow_offset,
                    stack.shadow_feather,
                    stack.shadow_strength,
                );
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
            if let Some(widget) = push_named(widgets, WidgetKind::Button, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.button.disabled = button.disabled;
                slot.disabled = button.disabled;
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
            if let Some(widget) = push_named(widgets, WidgetKind::Toggle, index, name)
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
            if let Some(widget) = push_named(widgets, WidgetKind::Slider, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.slider = snapped_slider(slider.value, slider.min, slider.max, slider.detents);
            }
            let mut style =
                UIStyle::sized(slider.width.unwrap_or(0.0), slider.height.unwrap_or(64.0));
            style.width = slider.width;
            UINode::new(style)
        }
        WidgetDef::Scroll(scroll) => {
            if let Some(widget) = push_named(widgets, WidgetKind::ScrollContainer, index, name)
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
            if let Some(widget) = push_named(widgets, WidgetKind::Image, index, name)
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
            push_named(widgets, WidgetKind::Modal, index, name);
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
            let style = UIStyle::column()
                .with_position(Position::Absolute)
                .with_inset([0.0; 4])
                .with_align(Align::Center)
                .with_justify(Justify::Center);
            UINode::with_children(style, children).with_overlay(true)
        }
        WidgetDef::ProgressBar(def) => {
            if let Some(widget) = push_named(widgets, WidgetKind::ProgressBar, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.slider = snapped_slider(def.value, def.min, def.max, 0);
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(28.0));
            style.width = def.width;
            UINode::new(style)
        }
        WidgetDef::Gauge(def) => {
            if let Some(widget) = push_named(widgets, WidgetKind::Gauge, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.slider = snapped_slider(def.value, def.min, def.max, 0);
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(120.0));
            style.width = def.width;
            UINode::new(style)
        }
        WidgetDef::Badge(def) => {
            let label = widgets.authored_label(&def.label);
            if let Some(widget) = push_named(widgets, WidgetKind::Badge, index, name)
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
                && let Some(widget) = push_named(widgets, WidgetKind::Panel, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.card = card_style(
                    fill,
                    grid.corner_radius,
                    grid.border,
                    grid.border_width,
                    grid.shadow_offset,
                    grid.shadow_feather,
                    grid.shadow_strength,
                );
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
                        if !node.overlay
                            && node.style.width.is_none()
                            && node.style.flex_grow == 0.0
                        {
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
            if let Some(widget) = push_named(widgets, WidgetKind::RadialDial, index, name)
                && let Some(slot) = widgets.slot_mut(widget)
            {
                slot.slider = snapped_slider(def.value, def.min, def.max, def.detents);
                slot.show_value = def.show_value;
            }
            let mut style = UIStyle::sized(def.width.unwrap_or(0.0), def.height.unwrap_or(160.0));
            style.width = def.width;
            UINode::new(style)
        }
    }
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
