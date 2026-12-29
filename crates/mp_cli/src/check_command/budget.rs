//! Frame budget reporting and per-scene `budgets.json` gating for `mp check`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Per-scene budget ceilings loaded from `budgets.json`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct SceneBudgetCeiling {
    pub draw_calls: Option<u64>,
    pub batch_count: Option<u64>,
    pub allocations: Option<u64>,
    pub p95_ms: Option<f64>,
}

/// Optional project-level `budgets.json` file schema.
#[derive(Clone, Debug, Default, Deserialize)]
struct BudgetsFile {
    #[serde(default)]
    scenes: BTreeMap<String, SceneBudgetCeiling>,
}

/// Measured deterministic render/sim budget metrics for one `mp check` run.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct MeasuredBudget {
    pub draw_calls: u64,
    pub batch_count: u64,
    pub allocations: u64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
}

/// One over-budget violation emitted when a declared ceiling is exceeded.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct BudgetViolation {
    pub metric: &'static str,
    pub measured: f64,
    pub ceiling: f64,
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
    if let Some(max) = c.draw_calls
        && measured.draw_calls > max
    {
        violations.push(BudgetViolation {
            metric: "draw_calls",
            measured: measured.draw_calls as f64,
            ceiling: max as f64,
        });
    }
    if let Some(max) = c.batch_count
        && measured.batch_count > max
    {
        violations.push(BudgetViolation {
            metric: "batch_count",
            measured: measured.batch_count as f64,
            ceiling: max as f64,
        });
    }
    if let Some(max) = c.allocations
        && measured.allocations > max
    {
        violations.push(BudgetViolation {
            metric: "allocations",
            measured: measured.allocations as f64,
            ceiling: max as f64,
        });
    }
    if let Some(max) = c.p95_ms
        && measured.p95_ms > max
    {
        violations.push(BudgetViolation {
            metric: "p95_ms",
            measured: measured.p95_ms,
            ceiling: max,
        });
    }
    violations
}

/// Computes `p50`/`p95`/`p99` percentiles from raw tick durations in milliseconds.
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
        obj["error"] = json!(format!(
            "over budget: {} measured {} > ceiling {}",
            first.metric, first.measured, first.ceiling
        ));
    }
    obj
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_gate_passes_within_ceiling_and_fails_when_exceeded() {
        let measured = MeasuredBudget {
            draw_calls: 12,
            batch_count: 4,
            allocations: 0,
            p50_ms: 0.4,
            p95_ms: 1.2,
            p99_ms: 1.8,
        };
        let ok_ceiling = SceneBudgetCeiling {
            draw_calls: Some(16),
            batch_count: Some(8),
            allocations: Some(0),
            p95_ms: None,
        };
        assert!(evaluate_budget(&measured, Some(&ok_ceiling)).is_empty());

        let tight = SceneBudgetCeiling {
            draw_calls: Some(4),
            batch_count: Some(2),
            allocations: None,
            p95_ms: Some(0.5),
        };
        let v = evaluate_budget(&measured, Some(&tight));
        assert_eq!(v.len(), 3);
        let stage = budget_stage_json(&measured, &v, true);
        assert_eq!(stage["ok"], false);
        assert_eq!(stage["error_code"], "BUDGET_EXCEEDED");
        assert!(
            stage["error"]
                .as_str()
                .unwrap()
                .contains("over budget: draw_calls measured 12 > ceiling 4")
        );
    }

    #[test]
    fn malformed_budgets_json_fails_closed() {
        let dir = std::env::temp_dir().join(format!("mp-budgets-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("budgets.json"), "{not json").unwrap();
        let err = load_scene_ceiling(&dir, "scenes/main.scene.json").expect_err("must fail closed");
        assert_eq!(err.code, crate::EXIT_VALIDATION);
        assert!(err.message.contains("invalid"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
