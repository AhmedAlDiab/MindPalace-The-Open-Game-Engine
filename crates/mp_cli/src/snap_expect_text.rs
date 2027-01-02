//! Repeatable `--expect-text <TARGET=EXPECTED>` assertion helper for `mp snap`.

use mp_runtime::GameApp;
use mp_runtime::ui::{UiTree, UiValue, WidgetKind};
use mp_schema::TextMsdf;
use serde_json::{Value, json};

use crate::CliError;

/// One parsed `<TARGET=EXPECTED>` text assertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextAssertion {
    pub(crate) target: String,
    pub(crate) expected: String,
}

/// First mismatch produced when checking a list of [`TextAssertion`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextMismatch {
    pub(crate) target: String,
    pub(crate) expected: String,
    pub(crate) actual: Option<String>,
}

impl TextAssertion {
    /// Parse a raw `TARGET=EXPECTED` specification (exit 1 on malformed input).
    pub(crate) fn parse(raw: &str) -> Result<Self, CliError> {
        let Some((target, expected)) = raw.split_once('=') else {
            return Err(CliError::validation(format!(
                "invalid --expect-text `{raw}`: expected <TARGET=EXPECTED>"
            )));
        };
        let target = target.trim();
        if target.is_empty() {
            return Err(CliError::validation(format!(
                "invalid --expect-text `{raw}`: target name must not be empty"
            )));
        }
        Ok(Self {
            target: target.to_owned(),
            expected: expected.to_owned(),
        })
    }
}

/// Check every assertion against `TextMsdf` entities and UI widget/text nodes.
pub(crate) fn evaluate_all(
    app: &GameApp,
    ui: Option<&UiTree>,
    assertions: &[TextAssertion],
) -> Result<usize, TextMismatch> {
    for assertion in assertions {
        let actual = lookup_text(app, ui, &assertion.target);
        if actual.as_deref() != Some(assertion.expected.as_str()) {
            return Err(TextMismatch {
                target: assertion.target.clone(),
                expected: assertion.expected.clone(),
                actual,
            });
        }
    }
    Ok(assertions.len())
}

/// Look up text by live/pending UI label, UI text node, authored UI fallback, or `TextMsdf` entity.
pub(crate) fn lookup_text(app: &GameApp, ui: Option<&UiTree>, target: &str) -> Option<String> {
    if let Some(label) = app.ui_mutations().entries().iter().find_map(|entry| {
        if entry.name.as_str() == target
            && let UiValue::Label(label) = &entry.value
        {
            Some(label.as_str().to_owned())
        } else {
            None
        }
    }) {
        return Some(label);
    }
    if let Some(tree) = ui {
        if let Some(w_id) = tree.widget_by_name(target)
            && let Some(slot) = tree.widgets().slot(w_id)
            && matches!(
                slot.kind,
                WidgetKind::Button | WidgetKind::Toggle | WidgetKind::Badge
            )
        {
            return Some(slot.label.as_str().to_owned());
        }
        if let Some(node_id) = tree.node_by_name(target)
            && let Some(slot) = tree.widgets().texts().iter().find(|s| s.node == node_id)
        {
            return Some(slot.text.as_str().to_owned());
        }
    } else if let Some(text) = app.ui_get_text(target) {
        return Some(text.to_owned());
    }
    let snap = app.snapshot();
    for entity in &snap.entities {
        if entity.name.as_deref() == Some(target) || entity.id.to_string() == target {
            let sid = mp_core::StableId(entity.id);
            if let Ok(text_comp) = app.world().get::<&TextMsdf>(sid) {
                return Some(text_comp.text.clone());
            }
        }
    }
    None
}

/// Build the compact JSON divergence payload for a failed `--expect-text`.
pub(crate) fn mismatch_json(scene: &str, out: &str, tick: u64, mismatch: &TextMismatch) -> Value {
    let actual_display = mismatch.actual.as_deref().unwrap_or("<missing>");
    json!({
        "ok": false,
        "exit_code": crate::EXIT_DIVERGENCE,
        "scene": scene,
        "out": out,
        "tick": tick,
        "target": mismatch.target,
        "expected": mismatch.expected,
        "actual": mismatch.actual,
        "error": format!(
            "text assertion failed for `{}`: expected {:?}, got {:?}",
            mismatch.target, mismatch.expected, actual_display
        ),
    })
}

#[cfg(test)]
#[path = "snap_expect_text_tests.rs"]
mod tests;
