//! Authored widget tree -> layout nodes.

use mp_schema::{StackDirection, WidgetDef};
use mp_ui::{UINode, UIStyle};

use super::set::WidgetSet;
use super::widgets::{SliderState, WidgetKind};

pub(super) fn build(def: &WidgetDef, cursor: &mut u16, widgets: &mut WidgetSet) -> UINode {
    let index = *cursor;
    *cursor = cursor.saturating_add(1);
    match def {
        WidgetDef::Stack(stack) => {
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
            widgets.push_sized_text(index, &text.text, Some(text.size));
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
                slot.slider = SliderState {
                    value: slider.value,
                    min: slider.min,
                    max: slider.max,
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
    }
}
