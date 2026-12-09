//! HUD tree, hit testing and widget state.
//!
//! [`UiTree`] pairs an [`mp_ui::UINode`] tree with one reusable layout engine,
//! its cached layout, the widget table and the hit map. Rebuilding the root and
//! calling [`UiTree::update`] each frame performs no heap allocation once the
//! tree is warm (proven by `tests/zero_allocation_ui.rs`).

mod build;
pub mod hit;
pub mod set;
pub mod tree;
pub mod widgets;

pub use hit::{HitMap, HitTarget, MAX_HIT_TARGETS};
pub use set::{WidgetSet, WidgetSlot};
pub use tree::UiTree;
pub use widgets::{
    ButtonState, MAX_WIDGET_EVENTS, MAX_WIDGETS, ScrollState, SliderState, ToggleState,
    WidgetEvent, WidgetEventSink, WidgetKind,
};
