//! Predicate parser and evaluator for `mp sim --until <PREDICATE>`.

use mp_runtime::Snapshot;
use serde_json::Value;

use crate::CliError;

/// Comparison operator supported by `--until`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UntilOp {
    Eq,
    Ne,
}

/// Parsed `<entity>.<Component>.<field>==<value>` (or `!=`) stop predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UntilPredicate {
    pub(crate) entity: String,
    pub(crate) component: String,
    pub(crate) field: String,
    pub(crate) op: UntilOp,
    pub(crate) expected: String,
}

impl UntilPredicate {
    /// Parse a `--until` predicate string, returning exit-1 validation error on bad syntax.
    pub(crate) fn parse(raw: &str) -> Result<Self, CliError> {
        let trimmed = raw.trim();
        let (lhs, op, rhs) = if let Some((l, r)) = trimmed.split_once("==") {
            (l.trim(), UntilOp::Eq, r.trim())
        } else if let Some((l, r)) = trimmed.split_once("!=") {
            (l.trim(), UntilOp::Ne, r.trim())
        } else {
            return Err(CliError::validation(format!(
                "invalid --until predicate `{raw}`: expected <entity>.<Component>.<field>==<value> or !=<value>"
            )));
        };
        let parts: Vec<&str> = lhs.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.trim().is_empty()) || rhs.is_empty() {
            return Err(CliError::validation(format!(
                "invalid --until predicate `{raw}`: expected <entity>.<Component>.<field>==<value> or !=<value>"
            )));
        }
        Ok(Self {
            entity: parts[0].trim().to_owned(),
            component: parts[1].trim().to_owned(),
            field: parts[2].trim().to_owned(),
            op,
            expected: rhs.to_owned(),
        })
    }

    /// Evaluate the predicate against `snapshot`.
    pub(crate) fn matches(&self, snapshot: &Snapshot) -> bool {
        let Some(entity) = snapshot.entities.iter().find(|e| {
            e.name.as_deref() == Some(self.entity.as_str()) || e.id.to_string() == self.entity
        }) else {
            return false;
        };
        let Some(comp) = entity.components.get(&self.component) else {
            return false;
        };
        let Some(actual) = comp.get(&self.field) else {
            return false;
        };
        let eq = json_matches_literal(actual, &self.expected);
        match self.op {
            UntilOp::Eq => eq,
            UntilOp::Ne => !eq,
        }
    }
}

fn json_matches_literal(actual: &Value, expected: &str) -> bool {
    match actual {
        Value::Bool(b) => {
            if expected == "true" {
                *b
            } else if expected == "false" {
                !*b
            } else {
                false
            }
        }
        Value::Number(n) => {
            if let Ok(exp_f) = expected.parse::<f64>()
                && let Some(act_f) = n.as_f64()
            {
                (act_f - exp_f).abs() <= 1e-5
            } else {
                n.to_string() == expected
            }
        }
        Value::String(s) => s == expected || s == expected.trim_matches('"'),
        Value::Null => expected == "null",
        other => other == expected,
    }
}

#[cfg(test)]
#[path = "sim_until_tests.rs"]
mod tests;
