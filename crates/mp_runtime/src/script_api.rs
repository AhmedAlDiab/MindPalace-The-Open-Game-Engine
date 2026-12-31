//! Script-facing runtime helpers: keyboard edge queries, UI text/widget
//! lookups and playtest state reporting.

use mp_schema::WidgetDef;

use crate::{GameApp, PlaytestHint};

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

fn find_authored<'a>(def: &'a WidgetDef, name: &str) -> Option<&'a WidgetDef> {
    if widget_name(def) == Some(name) {
        return Some(def);
    }
    match def {
        WidgetDef::Stack(d) => d.children.iter().find_map(|c| find_authored(c, name)),
        WidgetDef::GridLayout(d) => d.children.iter().find_map(|c| find_authored(c, name)),
        WidgetDef::Scroll(d) => d.children.iter().find_map(|c| find_authored(c, name)),
        WidgetDef::Modal(d) => d.children.iter().find_map(|c| find_authored(c, name)),
        _ => None,
    }
}

fn authored_text(def: &WidgetDef) -> Option<&str> {
    match def {
        WidgetDef::Text(d) => Some(d.text.as_str()),
        WidgetDef::Button(d) => Some(d.label.as_str()),
        WidgetDef::Toggle(d) => Some(d.label.as_str()),
        WidgetDef::Badge(d) => Some(d.label.as_str()),
        _ => None,
    }
}

impl GameApp {
    /// Iterate over canonical key codes pressed during the current tick.
    pub fn keys_just_pressed(&self) -> impl Iterator<Item = &str> {
        self.keyboard.keys_just_pressed()
    }

    /// Return the current text of a named UI widget, `Text` node or live
    /// runtime badge without allocating. A queued [`crate::ui::UiValue::Label`]
    /// mutation wins over the authored or live badge label. Names compare by
    /// exact byte length, including embedded NULs and UTF-8.
    pub fn ui_get_text(&self, name: &str) -> Option<&str> {
        if name.is_empty() {
            return None;
        }
        for entry in self.ui_mutations.entries() {
            if entry.name.as_str() == name
                && let crate::ui::UiValue::Label(label) = &entry.value
            {
                return Some(label.as_str());
            }
        }
        if let Some(badge) = self.ui_badges.iter().find(|badge| badge.name() == name) {
            return Some(badge.label());
        }
        let doc = self.scene.ui.as_ref()?;
        find_authored(&doc.root, name).and_then(authored_text)
    }

    /// Return `true` when `name` identifies an authored widget/`Text` node, a
    /// live runtime badge or has a pending UI mutation queued for it.
    pub fn ui_has_widget(&self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        if self
            .ui_mutations
            .entries()
            .iter()
            .any(|entry| entry.name.as_str() == name)
        {
            return true;
        }
        if self.ui_badges.iter().any(|badge| badge.name() == name) {
            return true;
        }
        self.scene
            .ui
            .as_ref()
            .is_some_and(|doc| find_authored(&doc.root, name).is_some())
    }

    /// Alias for [`Self::ui_has_widget`].
    pub fn ui_widget_exists(&self, name: &str) -> bool {
        self.ui_has_widget(name)
    }

    /// Set the semantic playtest state reported to `mp playtest`.
    ///
    /// `"progress"` keeps [`PlaytestHint::Playing`] and stores the optional
    /// progress metric; `"won"` and `"lost"` store the optional score metric.
    /// `"playing"`, `"awaiting_input"` and `"paused"` mirror the other hints.
    /// Returns `false` for unknown states or non-finite metrics.
    pub fn set_playtest_state(&mut self, state: &str, metric: Option<f32>) -> bool {
        if metric.is_some_and(|value| !value.is_finite()) {
            return false;
        }
        match state {
            "progress" => {
                self.playtest_hint = PlaytestHint::Playing;
                self.playtest_progress = metric;
                self.playtest_metric = None;
            }
            "won" => {
                self.playtest_hint = PlaytestHint::Won;
                self.playtest_progress = None;
                self.playtest_metric = metric;
            }
            "lost" => {
                self.playtest_hint = PlaytestHint::Lost;
                self.playtest_progress = None;
                self.playtest_metric = metric;
            }
            "playing" => {
                self.playtest_hint = PlaytestHint::Playing;
                self.playtest_progress = None;
                self.playtest_metric = None;
            }
            "awaiting_input" => {
                self.playtest_hint = PlaytestHint::AwaitingInput;
                self.playtest_progress = None;
                self.playtest_metric = None;
            }
            "paused" => {
                self.playtest_hint = PlaytestHint::Paused;
                self.playtest_progress = None;
                self.playtest_metric = None;
            }
            _ => return false,
        }
        true
    }

    /// Return the latest progress metric reported for `"progress"`.
    pub fn playtest_progress(&self) -> Option<f32> {
        self.playtest_progress
    }

    /// Return the latest score metric reported for `"won"` or `"lost"`.
    pub fn playtest_metric(&self) -> Option<f32> {
        self.playtest_metric
    }
}

#[cfg(test)]
#[path = "script_api_tests.rs"]
mod script_api_tests;
