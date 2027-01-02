//! Predicate (`--until`) and text-assertion (`--expect-text`) helpers for `mp_runner`.

use mp_runtime::ui::{UiTree, UiValue, WidgetKind};
use mp_runtime::{GameApp, Snapshot};
use mp_schema::TextMsdf;
use serde_json::{Value, json};

use crate::host::{EXIT_DIVERGENCE, RunnerError};

pub(crate) struct UntilPredicate {
    entity: String,
    component: String,
    field: String,
    negate: bool,
    expected: String,
}

impl UntilPredicate {
    pub(crate) fn parse(raw: &str) -> Result<Self, RunnerError> {
        let trimmed = raw.trim();
        let (lhs, negate, rhs) = if let Some((l, r)) = trimmed.split_once("==") {
            (l.trim(), false, r.trim())
        } else if let Some((l, r)) = trimmed.split_once("!=") {
            (l.trim(), true, r.trim())
        } else {
            return Err(RunnerError::validation(format!(
                "invalid --until predicate `{raw}`: expected <entity>.<Component>.<field>==<value> or !=<value>"
            )));
        };
        let parts: Vec<&str> = lhs.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.trim().is_empty()) || rhs.is_empty() {
            return Err(RunnerError::validation(format!(
                "invalid --until predicate `{raw}`: expected <entity>.<Component>.<field>==<value> or !=<value>"
            )));
        }
        Ok(Self {
            entity: parts[0].trim().to_owned(),
            component: parts[1].trim().to_owned(),
            field: parts[2].trim().to_owned(),
            negate,
            expected: rhs.to_owned(),
        })
    }

    pub(crate) fn matches(&self, snapshot: &Snapshot) -> bool {
        let Some(entity) = snapshot.entities.iter().find(|e| {
            e.name.as_deref() == Some(self.entity.as_str()) || e.id.to_string() == self.entity
        }) else {
            return false;
        };
        let Some(actual) = entity
            .components
            .get(&self.component)
            .and_then(|c| c.get(&self.field))
        else {
            return false;
        };
        let eq = match actual {
            Value::Bool(b) => {
                if self.expected == "true" {
                    *b
                } else if self.expected == "false" {
                    !*b
                } else {
                    false
                }
            }
            Value::Number(n) => n
                .as_f64()
                .zip(self.expected.parse::<f64>().ok())
                .map_or_else(
                    || n.to_string() == self.expected,
                    |(a, b)| (a - b).abs() <= 1e-5,
                ),
            Value::String(s) => *s == self.expected || s == self.expected.trim_matches('"'),
            Value::Null => self.expected == "null",
            other => *other == self.expected,
        };
        if self.negate { !eq } else { eq }
    }
}

pub(crate) fn check_expect_text(
    app: &GameApp,
    ui: Option<&UiTree>,
    scene: &str,
    out: &str,
    raw_assertions: &[&str],
) -> Result<usize, (RunnerError, Value)> {
    for raw in raw_assertions {
        let Some((target, expected)) = raw.split_once('=') else {
            let err = RunnerError::validation(format!(
                "invalid --expect-text `{raw}`: expected <TARGET=EXPECTED>"
            ));
            return Err((
                err,
                json!({ "ok": false, "exit_code": 1, "error": format!("invalid --expect-text `{raw}`") }),
            ));
        };
        let target = target.trim();
        if target.is_empty() {
            let err = RunnerError::validation(format!(
                "invalid --expect-text `{raw}`: target name must not be empty"
            ));
            return Err((
                err,
                json!({ "ok": false, "exit_code": 1, "error": "empty target" }),
            ));
        }
        let actual = lookup_text(app, ui, target);
        if actual.as_deref() != Some(expected) {
            let actual_display = actual.as_deref().unwrap_or("<missing>");
            let msg = format!(
                "text assertion failed for `{target}`: expected {expected:?}, got {actual_display:?}"
            );
            let payload = json!({
                "ok": false,
                "exit_code": EXIT_DIVERGENCE,
                "scene": scene,
                "out": out,
                "tick": app.tick(),
                "target": target,
                "expected": expected,
                "actual": actual,
                "error": msg,
            });
            return Err((RunnerError::divergence(msg), payload));
        }
    }
    Ok(raw_assertions.len())
}

fn lookup_text(app: &GameApp, ui: Option<&UiTree>, target: &str) -> Option<String> {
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
    for entity in app.snapshot().entities {
        if entity.name.as_deref() == Some(target) || entity.id.to_string() == target {
            let sid = mp_core::StableId(entity.id);
            if let Ok(text_comp) = app.world().get::<&TextMsdf>(sid) {
                return Some(text_comp.text.clone());
            }
        }
    }
    None
}
