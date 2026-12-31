//! HUD tree, hit testing and widget state.
//!
//! [`UiTree`] pairs an [`mp_ui::UINode`] tree with one reusable layout engine,
//! its cached layout, the widget table and the hit map. Rebuilding the root and
//! calling [`UiTree::update`] each frame performs no heap allocation once the
//! tree is warm (proven by `tests/zero_allocation_ui.rs`).

mod badges;
mod build;
pub mod card_layout;
pub mod diagnostics;
pub mod format;
pub mod headless_ui;
pub mod hit;
pub mod image;
pub mod mutations;
pub mod overlays;
mod pin_subtree;
mod pin_table;
pub mod pins;
mod presentation;
pub mod render;
pub mod render_overlays;
pub mod set;
pub mod theme;
pub mod tree;
pub mod widgets;

pub(crate) use badges::Badge;
pub use card_layout::{CardTransform, card_fan_transforms, card_rack_transforms};
pub use diagnostics::{
    MAX_PROBLEMS, MAX_SUMMARY_WARNINGS, UiDiagnostics, UiSummary, UiWidgetDiag, diagnose_ui,
};
pub use format::{format_compact, format_compact_into};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use headless_ui::render_headless_ui;
pub use headless_ui::{prepare_ui, styled_ui_for, ui_diagnostics_for, ui_style_for};
pub use hit::{HitMap, HitTarget, MAX_HIT_TARGETS};
pub use image::ui_tree_for;
pub use mp_ui::{PinAnchor, anchored_rect, clamp_rect_inside};
pub use mutations::{UiMutation, UiMutations, UiValue};
pub use overlays::{
    MAX_MODAL_DEPTH, MAX_TOASTS, ModalEntry, ModalStack, Spotlight, Toast, ToastQueue,
};
pub use pin_table::{MAX_PINS, Pin, PinTable, PinTarget};
pub use render::{FontRef, UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes};
pub use set::{WidgetSet, WidgetSlot};
pub use theme::UiTheme;
pub use tree::UiTree;
pub use widgets::{
    ButtonState, ImageState, LabelBuf, MAX_LABEL_BYTES, MAX_TEXTS, MAX_WIDGET_EVENTS,
    MAX_WIDGET_NAME_BYTES, MAX_WIDGETS, NameBuf, ScrollState, SliderState, TextSlot, ToggleState,
    WidgetEvent, WidgetEventSink, WidgetKind,
};

#[cfg(test)]
#[path = "exclusive_modal_tests.rs"]
mod exclusive_modal_tests;
#[cfg(test)]
#[path = "modal_toggle_tests.rs"]
mod modal_toggle_tests;
