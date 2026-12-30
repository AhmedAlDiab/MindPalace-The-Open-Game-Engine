//! Frame budget reporting and per-scene `budgets.json` gating for `mp check`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Per-scene budget ceilings loaded from `budgets.json`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SceneBudgetCeiling {
    pub draw_calls: Option<u64>,
    pub batch_count: Option<u64>,
    pub allocations: Option<u64>,
    pub p95_ms: Option<f64>,
}

/// Optional project-level `budgets.json` file schema.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetsFile {
    #[serde(default)]
    scenes: BTreeMap<String, SceneBudgetCeiling>,
}

/// Measured deterministic render/sim budget metrics for one `mp check` run.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct MeasuredBudget {
    pub draw_calls: Option<u64>,
    pub batch_count: Option<u64>,
    pub allocations: Option<u64>,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
}

/// One over-budget or unmeasured-ceiling violation emitted when a declared ceiling cannot be met.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct BudgetViolation {
    pub metric: &'static str,
    pub measured: Option<f64>,
    pub ceiling: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn normalize_scene_key(raw: &str) -> String {
    let slash = raw.replace('\\', "/");
    slash.strip_prefix("./").unwrap_or(&slash).to_owned()
}

/// Loads the optional per-scene ceiling from `<root>/budgets.json`.
///
/// Missing files return `Ok(None)`; unreadable or malformed JSON fails closed
/// with a validation error so a corrupt budget file never disables gating.
pub(crate) fn load_scene_ceiling(
    root: &Path,
    scene_rel: &str,
) -> Result<Option<SceneBudgetCeiling>, crate::CliError> {
    let path = root.join("budgets.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(crate::CliError::validation(format!(
                "could not read {}: {err}",
                path.display()
            )));
        }
    };
    let file: BudgetsFile = serde_json::from_str(&text)
        .map_err(|err| crate::CliError::validation(format!("invalid {}: {err}", path.display())))?;
    let target = normalize_scene_key(scene_rel);
    Ok(file
        .scenes
        .into_iter()
        .find(|(k, _)| normalize_scene_key(k) == target)
        .map(|(_, v)| v))
}

/// Evaluates measured metrics against an optional ceiling.
///
/// Timing (`p95_ms`) is only gated when `ceiling.p95_ms` is explicitly declared,
/// keeping CI flake-free by default.
pub(crate) fn evaluate_budget(
    measured: &MeasuredBudget,
    ceiling: Option<&SceneBudgetCeiling>,
) -> Vec<BudgetViolation> {
    let Some(c) = ceiling else {
        return Vec::new();
    };
    let mut violations = Vec::new();
    if let Some(max) = c.draw_calls {
        match measured.draw_calls {
            Some(val) if val > max => violations.push(BudgetViolation {
                metric: "draw_calls",
                measured: Some(val as f64),
                ceiling: max as f64,
                reason: None,
            }),
            None => violations.push(BudgetViolation {
                metric: "draw_calls",
                measured: None,
                ceiling: max as f64,
                reason: Some(
                    "draw_calls ceiling declared in budgets.json cannot be verified because snap stage was skipped"
                        .to_owned(),
                ),
            }),
            _ => {}
        }
    }
    if let Some(max) = c.batch_count {
        match measured.batch_count {
            Some(val) if val > max => violations.push(BudgetViolation {
                metric: "batch_count",
                measured: Some(val as f64),
                ceiling: max as f64,
                reason: None,
            }),
            None => violations.push(BudgetViolation {
                metric: "batch_count",
                measured: None,
                ceiling: max as f64,
                reason: Some(
                    "batch_count ceiling declared in budgets.json cannot be verified because snap stage was skipped"
                        .to_owned(),
                ),
            }),
            _ => {}
        }
    }
    if let Some(max) = c.allocations {
        match measured.allocations {
            Some(val) if val > max => violations.push(BudgetViolation {
                metric: "allocations",
                measured: Some(val as f64),
                ceiling: max as f64,
                reason: None,
            }),
            None => violations.push(BudgetViolation {
                metric: "allocations",
                measured: None,
                ceiling: max as f64,
                reason: Some(
                    "allocations ceiling declared in budgets.json cannot be verified because sim did not measure allocations"
                        .to_owned(),
                ),
            }),
            _ => {}
        }
    }
    if let Some(max) = c.p95_ms
        && measured.p95_ms > max
    {
        violations.push(BudgetViolation {
            metric: "p95_ms",
            measured: Some(measured.p95_ms),
            ceiling: max,
            reason: None,
        });
    }
    violations
}

/// Computes `p50`/`p95`/`p99` percentiles from raw tick durations in milliseconds.
#[allow(dead_code)]
pub(crate) fn percentiles(samples: &mut [f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let at = |pct: f64| -> f64 {
        let idx = ((samples.len() - 1) as f64 * pct).round() as usize;
        (samples[idx] * 1000.0).round() / 1000.0
    };
    (at(0.50), at(0.95), at(0.99))
}

/// Serializes the `budget` stage object for `mp check --json`.
pub(crate) fn budget_stage_json(
    measured: &MeasuredBudget,
    violations: &[BudgetViolation],
    include_timings: bool,
) -> Value {
    let mut obj = json!({
        "name": "budget",
        "ok": violations.is_empty(),
        "draw_calls": measured.draw_calls,
        "batch_count": measured.batch_count,
        "allocations": measured.allocations,
    });
    if include_timings {
        obj["p50_ms"] = json!(measured.p50_ms);
        obj["p95_ms"] = json!(measured.p95_ms);
        obj["p99_ms"] = json!(measured.p99_ms);
    }
    if !violations.is_empty() {
        obj["error_code"] = json!("BUDGET_EXCEEDED");
        obj["violations"] = json!(violations);
        let first = &violations[0];
        let msg = if let Some(reason) = &first.reason {
            reason.clone()
        } else {
            format!(
                "over budget: {} measured {} > ceiling {}",
                first.metric,
                first.measured.unwrap_or(0.0),
                first.ceiling
            )
        };
        obj["error"] = json!(msg);
    }
    obj
}

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
